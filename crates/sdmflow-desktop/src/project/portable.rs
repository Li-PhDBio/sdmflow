use super::*;
use std::io::Read;

fn copy_checked(from: &Path, to: &Path, digest: &str, progress: &Progress) -> Result<()> {
    if !from.symlink_metadata()?.is_file() {
        return Err("SDMFLOW_PORTABLE_FILE".into());
    }
    fs::create_dir_all(to.parent().ok_or("SDMFLOW_PORTABLE_PATH")?)?;
    let mut input = File::open(from)?;
    let mut out = File::create_new(to)?;
    let mut buf = vec![0; 256 * 1024];
    loop {
        progress.check()?;
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
    }
    out.sync_all()?;
    drop(out);
    if checksum(to)? != digest {
        return Err(format!("SDMFLOW_PORTABLE_CHANGED: {}", from.display()).into());
    }
    Ok(())
}

pub fn input_paths(p: &mut Project) -> impl Iterator<Item = &mut PathBuf> {
    std::iter::once(&mut p.observations)
        .chain(p.layers.iter_mut())
        .chain(p.priority_masks.iter_mut())
        .chain(p.bias_layer.iter_mut())
        .chain(p.mask.iter_mut())
        .chain(p.template.iter_mut())
        .chain(p.evaluation.iter_mut())
        .chain(
            p.enmeval
                .iter_mut()
                .filter_map(|o| o.background_file.as_mut()),
        )
        .chain(p.scenarios.values_mut().flatten())
        .chain(p.prediction_stacks.values_mut().flatten())
}

pub(super) fn absolute_inputs(p: &mut Project) -> Result<()> {
    for path in input_paths(p) {
        if path.is_relative() {
            *path = std::path::absolute(&*path)?;
        }
    }
    Ok(())
}

// 旧版只重写根工程。仅在外层清单确认该文件属于迁移包时，才使用包内输入。
pub(super) fn nested(dir: &Path, p: &mut Project) -> Result<()> {
    if dir.join("portable.json").try_exists()? {
        return Ok(());
    }
    for root in dir.ancestors().skip(1).take(7) {
        let rel = dir.strip_prefix(root)?;
        let Some(first) = rel.iter().next().and_then(|s| s.to_str()) else {
            continue;
        };
        if !matches!(first, "folds" | "ensembles") && !first.starts_with("PA") {
            continue;
        }
        if !root.join("portable.json").is_file() {
            continue;
        }
        let manifest = root.join("artifacts.json");
        let files = archive::json_file(&manifest)?;
        let key = rel
            .join("project.json")
            .to_string_lossy()
            .replace('\\', "/");
        if files.get(&key).is_none() {
            continue;
        }
        let audit_name = ["batch-audit.json", "audit.json", "preparation.json"]
            .into_iter()
            .find(|k| root.join(k).is_file())
            .ok_or("SDMFLOW_PORTABLE_INDEX")?;
        let audit = archive::json_file(&root.join(audit_name))?;
        if audit["artifacts_sha256"] != checksum(&manifest)?
            || files[&key] != checksum(&dir.join("project.json"))?
            || files["portable.json"] != checksum(&root.join("portable.json"))?
        {
            return Err("SDMFLOW_PORTABLE_INDEX".into());
        }
        let mut original: Project =
            serde_json::from_value(archive::json_file(&root.join("project.json"))?)?;
        check(root, &mut original)?;
        rebase(p, &original, root)?;
        break;
    }
    Ok(())
}
fn rebase(p: &mut Project, original: &Project, base: &Path) -> Result<BTreeMap<PathBuf, PathBuf>> {
    let mut original = original.clone();
    let mut reference = input_paths(&mut original);
    let mut changes = BTreeMap::new();
    for path in input_paths(p) {
        let rel = reference.next().ok_or("SDMFLOW_PORTABLE_PATH_COUNT")?;
        if path.file_name() != rel.file_name() {
            return Err("SDMFLOW_PORTABLE_PATH_MISMATCH".into());
        }
        let new = base.join(rel);
        changes.insert(path.clone(), new.clone());
        *path = new;
    }
    if reference.next().is_some() {
        return Err("SDMFLOW_PORTABLE_PATH_COUNT".into());
    }
    Ok(changes)
}

fn rewrite_children(
    root: &Path,
    project: &Project,
    children: &mut [String],
    progress: &Progress,
) -> Result<()> {
    children.sort_by_key(|s| std::cmp::Reverse(s.matches('/').count()));
    for key in children {
        progress.check()?;
        let file = root.join(&*key);
        let dir = file.parent().ok_or("SDMFLOW_PORTABLE_PATH")?;
        let mut local: Project = serde_json::from_value(archive::json_file(&file)?)?;
        let prefix = dir
            .strip_prefix(root)?
            .components()
            .map(|_| "..")
            .collect::<PathBuf>();
        let mapped = rebase(&mut local, project, &prefix)?;
        fs::write(&file, serde_json::to_vec_pretty(&local)?)?;
        let audit = dir.join("audit.json");
        if !audit.is_file() {
            continue;
        }
        let mut info = archive::json_file(&audit)?;
        info["project_sha256"] = json!(checksum(&file)?);
        if info["input_sha256"].is_object() {
            let old: BTreeMap<PathBuf, String> =
                serde_json::from_value(info["input_sha256"].take())?;
            let mut changed = BTreeMap::new();
            for (path, digest) in old {
                let name = mapped.get(&path).ok_or("SDMFLOW_PORTABLE_UNKNOWN_INPUT")?;
                changed.insert(name, digest);
            }
            info["input_sha256"] = json!(changed);
        }
        fs::write(&audit, serde_json::to_vec_pretty(&info)?)?;
        if dir.join("artifacts.json").is_file() {
            archive::seal(dir, "audit.json", progress)?;
        }
    }
    Ok(())
}

pub(super) fn check(dir: &Path, p: &mut Project) -> Result<()> {
    let file = dir.join("portable.json");
    if !file.try_exists()? {
        return Ok(());
    }
    let index = archive::json_file(&file)?;
    if index["version"] != 1 || index["project"] != checksum(&dir.join("project.json"))? {
        return Err("SDMFLOW_PORTABLE_INDEX".into());
    }
    let hashes: BTreeMap<PathBuf, String> = serde_json::from_value(index["inputs"].clone())?;
    let mut seen = HashSet::new();
    for path in input_paths(p) {
        let digest = hashes.get(path).ok_or("SDMFLOW_PORTABLE_MISSING")?;
        if !seen.insert(path.clone()) {
            continue;
        }
        let pieces = path.components().collect::<Vec<_>>();
        if pieces.len() != 3
            || !path.starts_with("sdmflow.inputs")
            || pieces
                .iter()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err("SDMFLOW_PORTABLE_PATH".into());
        }
        let mut target = dir.to_owned();
        for piece in pieces {
            target.push(piece);
            if target.symlink_metadata()?.is_symlink() {
                return Err("SDMFLOW_PORTABLE_PATH".into());
            }
        }
        if checksum(&target)? != *digest {
            return Err(format!("SDMFLOW_PORTABLE_CHANGED: {}", path.display()).into());
        }
    }
    if seen.len() != hashes.len() {
        return Err("SDMFLOW_PORTABLE_INDEX".into());
    }
    Ok(())
}

type Picker<'a> = dyn FnMut(&Path) -> Vec<PathBuf> + 'a;

fn input_digest(path: &Path, progress: &Progress) -> Result<String> {
    use sha2::{Digest, Sha256};
    if !path.symlink_metadata()?.is_file() {
        return Err("SDMFLOW_PORTABLE_FILE".into());
    }
    let mut reader = File::open(path)?;
    let mut sha = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        progress.check()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    Ok(format!("{:x}", sha.finalize()))
}

struct Recovery<'a> {
    picker: &'a mut Picker<'a>,
    candidates: BTreeMap<String, PathBuf>,
}

impl Recovery<'_> {
    fn locate(&mut self, original: &Path, digest: &str, progress: &Progress) -> Result<PathBuf> {
        if input_digest(original, progress).as_deref().ok() == Some(digest) {
            return Ok(original.to_owned());
        }
        progress.check()?;
        if !self.candidates.contains_key(digest) {
            let selected = (self.picker)(original);
            progress.check()?;
            if selected.is_empty() {
                return Err(format!(
                    "SDMFLOW_RELOCATE_MISSING: 未选择匹配文件 {}",
                    original.display()
                )
                .into());
            }
            for file in selected {
                progress.step(format!("核对备份 {}", file.display()))?;
                if let Ok(hash) = input_digest(&file, progress) {
                    self.candidates.entry(hash).or_insert(file);
                }
            }
            progress.check()?;
        }
        self.candidates.get(digest).cloned().ok_or_else(|| {
            format!(
                "SDMFLOW_RELOCATE_MISMATCH: 文件与原始内容不符 {}，需要 SHA-256 {}",
                original.display(),
                digest
            )
            .into()
        })
    }
}

// Reconstruct a damaged portable copy against its *original* signed-off
// checksums. Only input files are replaceable. Never reseal altered outputs.
fn repair_copy(
    source: &Path,
    root: &Path,
    audit_name: &str,
    files: &BTreeMap<String, String>,
    inputs: &BTreeMap<PathBuf, String>,
    recovery: &mut Recovery,
    progress: &Progress,
) -> Result<Summary> {
    let index = archive::json_file(&source.join("portable.json"))?;
    if index["inputs"] != json!(inputs)
        || !files.contains_key("portable.json")
        || !files.contains_key("project.json")
    {
        return Err("SDMFLOW_PORTABLE_INDEX".into());
    }
    let mut copies = Vec::new();
    for (key, digest) in files {
        progress.check()?;
        let mut path = source.to_owned();
        let rel = Path::new(key);
        let input = inputs.get(rel);
        if input.is_some()
            && (!key.starts_with("sdmflow.inputs/")
                || key.split('/').count() != 3
                || input != Some(digest))
        {
            return Err("SDMFLOW_PORTABLE_INDEX".into());
        }
        for part in key.split('/') {
            if matches!(part, "" | "." | "..")
                || part.contains(['\\', ':', '\0'])
                || part.ends_with(['.', ' '])
            {
                return Err("SDMFLOW_ARTIFACT_PATH".into());
            }
            path.push(part);
            match path.symlink_metadata() {
                Ok(m) if m.is_symlink() => return Err("SDMFLOW_ARTIFACT_PATH".into()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && input.is_some() => {}
                Err(e) => return Err(e.into()),
                _ => {}
            }
        }
        if input.is_some() {
            copies.push((path, rel, digest));
        } else {
            copy_checked(&path, &root.join(rel), digest, progress)?;
        }
    }
    if copies.len() != inputs.len() {
        return Err("SDMFLOW_PORTABLE_INDEX".into());
    }
    for (src, rel, digest) in copies {
        progress.step(format!("恢复输入 {}", rel.display()))?;
        let replacement = recovery.locate(&src, digest, progress)?;
        copy_checked(&replacement, &root.join(rel), digest, progress)?;
    }
    for name in [audit_name, "artifacts.json"] {
        let path = source.join(name);
        copy_checked(&path, &root.join(name), &checksum(&path)?, progress)?;
    }
    Project::load_for_preparation(&root.join("project.json"))?;
    restore(root)?.ok_or_else(|| "SDMFLOW_PORTABLE_INCOMPLETE".into())
}

pub fn recover_portable(
    source: &Path,
    out: &Path,
    progress: &Progress,
    mut choose: impl FnMut(&Path) -> Vec<PathBuf>,
) -> Result<Summary> {
    export(
        source,
        out,
        progress,
        Some(Recovery {
            picker: &mut choose,
            candidates: BTreeMap::new(),
        }),
    )
}

pub fn export_portable(source: &Path, out: &Path, progress: &Progress) -> Result<Summary> {
    export(source, out, progress, None)
}

fn export(
    source: &Path,
    out: &Path,
    progress: &Progress,
    mut recovery: Option<Recovery>,
) -> Result<Summary> {
    progress.step("检查原始结果与输入摘要")?;
    if out.try_exists()? {
        return Err("SDMFLOW_OUTPUT_EXISTS".into());
    }
    let source = source.canonicalize()?;
    let parent = out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    }
    .canonicalize()?;
    if parent.starts_with(&source) {
        return Err("SDMFLOW_PORTABLE_NESTED".into());
    }
    let audit_name = if source.join("preparation.json").is_file() {
        "preparation.json"
    } else if source.join("batch-audit.json").is_file() {
        "batch-audit.json"
    } else {
        "audit.json"
    };
    let mut audit = archive::json_file(&source.join(audit_name))?;
    let mut project: Project =
        serde_json::from_value(archive::json_file(&source.join("project.json"))?)?;
    let manifest = archive::json_file(&source.join("artifacts.json"))?;
    if audit["artifacts_sha256"] != checksum(&source.join("artifacts.json"))? {
        return Err("SDMFLOW_PORTABLE_INDEX".into());
    }
    let reference = if audit_name == "batch-audit.json" && audit["input_sha256"].is_null() {
        archive::json_file(&source.join("PA1_RUN1/audit.json"))?["input_sha256"].clone()
    } else {
        audit["input_sha256"].clone()
    };
    let original: BTreeMap<PathBuf, String> = serde_json::from_value(reference)?;
    let files: BTreeMap<String, String> = serde_json::from_value(manifest)?;
    let tmp = tempfile::Builder::new()
        .prefix(".partial-portable-")
        .tempdir_in(&parent)?;
    let root = tmp.path();
    if let Some(finder) = recovery.as_mut() {
        if files.contains_key("portable.json") {
            let summary = repair_copy(
                &source, root, audit_name, &files, &original, finder, progress,
            )?;
            progress.check()?;
            fs::rename(root, out)?;
            return Ok(summary);
        }
    }
    let summary = restore(&source)?.ok_or("SDMFLOW_PORTABLE_INCOMPLETE")?;
    let mut mapped = BTreeMap::<PathBuf, PathBuf>::new();
    let mut hashes = BTreeMap::new();
    for path in input_paths(&mut project) {
        if let Some(saved) = mapped.get(path) {
            *path = saved.clone();
            continue;
        }
        let digest = original.get(path).ok_or("SDMFLOW_PORTABLE_UNKNOWN_INPUT")?;
        let filename = path.file_name().ok_or("SDMFLOW_PORTABLE_PATH")?;
        let rel = PathBuf::from("sdmflow.inputs")
            .join(format!("{:03}", mapped.len() + 1))
            .join(filename);
        let src = if path.is_absolute() {
            path.clone()
        } else {
            source.join(&*path)
        };
        progress.step(format!("核对并复制输入 {}", filename.to_string_lossy()))?;
        let src = match recovery.as_mut() {
            Some(finder) => finder.locate(&src, digest, progress)?,
            None => src,
        };
        copy_checked(&src, &root.join(&rel), digest, progress)?;
        hashes.insert(rel.clone(), digest.clone());
        mapped.insert(path.clone(), rel.clone());
        *path = rel;
    }
    if hashes.len() != original.len() {
        return Err("SDMFLOW_PORTABLE_INCOMPLETE".into());
    }
    progress.step("复制已核验的模型、报告与投影")?;
    let mut children = Vec::new();
    for (key, digest) in files {
        if matches!(key.as_str(), "project.json" | "portable.json")
            || key.starts_with("sdmflow.inputs/")
        {
            continue;
        }
        if key.split('/').any(|part| {
            matches!(part, "" | "." | "..")
                || part.contains(['\\', ':', '\0'])
                || part.ends_with(['.', ' '])
        }) {
            return Err("SDMFLOW_ARTIFACT_PATH".into());
        }
        copy_checked(&source.join(&key), &root.join(&key), &digest, progress)?;
        if key.ends_with("/project.json") {
            children.push(key);
        }
    }
    fs::write(
        root.join("project.json"),
        serde_json::to_vec_pretty(&project)?,
    )?;
    rewrite_children(root, &project, &mut children, progress)?;
    let sha = checksum(&root.join("project.json"))?;
    fs::write(
        root.join("portable.json"),
        serde_json::to_vec_pretty(&json!({"version":1,"project":sha,"inputs":hashes}))?,
    )?;
    audit["input_sha256"] = json!(hashes);
    audit[if audit_name == "batch-audit.json" {
        "project"
    } else {
        "project_sha256"
    }] = json!(sha);
    fs::write(root.join(audit_name), serde_json::to_vec_pretty(&audit)?)?;
    archive::seal(root, audit_name, progress)?;
    Project::load_for_preparation(&root.join("project.json"))?;
    restore(root)?.ok_or("SDMFLOW_PORTABLE_INCOMPLETE")?;
    progress.check()?;
    fs::rename(root, out)?;
    Ok(summary)
}
