use super::*;
use sdmflow_engine::selection::{rank_binary, Ranking};
use std::io::{Read, Seek, SeekFrom};

const MAX_MEMBER: u64 = 512 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct Fold {
    pub model: Fitted,
    pub tuning: Option<serde_json::Value>,
}
impl Cache {
    fn hasher(&self, name: &str, fold: usize) -> Sha256 {
        let mut digest = Sha256::new();
        digest.update(self.key.as_bytes());
        digest.update(name.as_bytes());
        digest.update((fold as u64).to_le_bytes());
        digest
    }
    pub(super) fn read_fit(&self, name: &str, fold: usize) -> Option<Fold> {
        let path = self.path.join(format!("{name}-{fold}.fold"));
        let m = path.symlink_metadata().ok()?;
        if !m.is_file() || !(33..=MAX_MEMBER).contains(&m.len()) {
            return None;
        }
        let mut file = File::open(&path).ok()?;
        let mut expected = [0; 32];
        file.read_exact(&mut expected).ok()?;
        let mut content = Vec::new();
        file.take(MAX_MEMBER).read_to_end(&mut content).ok()?;
        let mut hash = self.hasher(name, fold);
        hash.update(&content);
        if hash.finalize()[..] != expected {
            return None;
        }
        serde_json::from_slice(&content).ok()
    }
    pub(super) fn store_fit(&self, name: &str, fold: usize, record: &Fold) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.path)?;
        let mut hash = self.hasher(name, fold);
        file.write_all(&[0; 32])?;
        {
            let mut contents = BufWriter::new(&mut file);
            serde_json::to_writer(&mut contents, record)?;
            contents.flush()?;
        }
        if file.as_file().metadata()?.len() > MAX_MEMBER {
            return Err("SDMFLOW_MEMBER_LIMIT".into());
        }
        file.seek(SeekFrom::Start(32))?;
        std::io::copy(&mut file, &mut hash)?;
        file.rewind()?;
        file.write_all(&hash.finalize())?;
        file.as_file().sync_all()?;
        file.persist(self.path.join(format!("{name}-{fold}.fold")))?;
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Member {
    pub algo: String,
    pub fold: usize,
    pub position: usize,
    pub directory: String,
    pub hash: String,
    pub selection: Ranking,
    pub other: BTreeMap<String, evaluation::Measures>,
}
impl Member {
    pub(super) fn id(&self, pa: usize, cv: usize, repetitions: usize) -> String {
        let run = if self.fold == 0 {
            "allRun".to_owned()
        } else {
            format!("RUN{}", self.fold)
        };
        if repetitions > 1 {
            format!("PA{pa}_CV{cv}_{run}_{}", self.algo)
        } else {
            format!("PA{pa}_{run}_{}", self.algo)
        }
    }
}

pub(super) fn write_model(root: &Path, p: &Project, b: &Bundle, kind: &str) -> Result<String> {
    fs::create_dir_all(root)?;
    let mut output = BufWriter::new(File::create(root.join("models.json"))?);
    serde_json::to_writer(&mut output, b)?;
    output.flush()?;
    let hash = checksum(&root.join("models.json"))?;
    fs::write(root.join("project.json"), serde_json::to_vec_pretty(p)?)?;
    fs::write(
        root.join("audit.json"),
        serde_json::to_vec_pretty(&json!({
            "status":"complete","kind":kind,"model_sha256":hash,
            "template_sha256":p.template.as_deref().map(checksum).transpose()?,
            "project_sha256":checksum(&root.join("project.json"))?
        }))?,
    )?;
    Ok(hash)
}

pub(super) fn verify_values(p: &Project, values: &[f64]) -> Result<()> {
    if values.iter().any(|&v| {
        !v.is_finite()
            || p.binary() && !(0. ..=1.).contains(&v)
            || p.factor() && (v.fract() != 0. || v < 0.)
    }) {
        return Err(
            "SDMFLOW_INVALID_PREDICTION: 预测值无效，检查分类变量是否出现训练集未覆盖的水平".into(),
        );
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(super) fn retain(
    p: &Project,
    dir: &Path,
    algo: &str,
    fold: usize,
    position: usize,
    features: &[String],
    classes: usize,
    rows: &[Record],
    external: &[Record],
    model: &Fitted,
    probs: &[f64],
    tuning: Option<&serde_json::Value>,
) -> Result<(Member, serde_json::Value, f64)> {
    verify_values(p, probs)?;
    let mut train_y = Vec::new();
    let mut train_p = Vec::new();
    let mut test_y = Vec::new();
    let mut test_p = Vec::new();
    let mut ranges = vec![(f64::INFINITY, f64::NEG_INFINITY); features.len()];
    for (r, &score) in rows.iter().zip(probs) {
        if fold > 0 && r.fold == fold {
            test_y.push(r.y);
            test_p.push(score)
        } else {
            train_y.push(r.y);
            train_p.push(score);
            for (v, &x) in ranges.iter_mut().zip(&r.x) {
                v.0 = v.0.min(x);
                v.1 = v.1.max(x);
            }
        }
    }
    let eval_y: Vec<_> = external.iter().map(|r| r.y).collect();
    let eval_p: Vec<_> = external.iter().map(|r| model.predict(&r.x)).collect();
    verify_values(p, &eval_p)?;
    let ranking = if p.binary() {
        rank_binary(
            (&train_y, &train_p),
            (fold > 0).then_some((&test_y[..], &test_p[..])),
            (!eval_y.is_empty()).then_some((&eval_y[..], &eval_p[..])),
        )?
    } else {
        Ranking::default()
    };
    let cutoff = if p.binary() && p.auto_threshold {
        evaluation::optimal_tss(&train_y, &train_p, 100)?.0
    } else {
        p.cutoff
    };
    let measure = |y: &[f64], v: &[f64]| -> Result<serde_json::Value> {
        if y.is_empty() {
            return Ok(serde_json::Value::Null);
        }
        if p.binary() {
            Ok(json!(evaluation::binary(y, v, cutoff)?))
        } else {
            p.measure(y, v, classes)
        }
    };
    let optima = if p.binary() {
        Some(evaluation::projection_optima(&train_y, &train_p, 100)?)
    } else {
        None
    };
    let mut other = BTreeMap::new();
    let mut detail = json!({"fold":fold,"n_train":train_y.len(),"n_test":test_y.len(),"training_cutoff":p.binary().then_some(cutoff),
        "n_evaluation":eval_y.len(),"training_optima":optima,"selection":ranking,"tuning":tuning});
    detail["base_settings"] = settings::snapshot(p, algo);
    let chosen = training::chosen_settings(p, algo, tuning)?;
    let p = chosen.as_ref().unwrap_or(p);
    detail["effective_settings"] = match tuning {
        Some(record) => record
            .get("effective_settings")
            .ok_or("SDMFLOW_MISSING_FIT_SETTINGS")?
            .clone(),
        None => detail["base_settings"].clone(),
    };
    if let Some(selection) = model.glm_selection() {
        detail["glm_selection"] = json!(selection);
    }
    if let Some(status) = convergence::diagnostic(model) {
        detail["convergence"] = status;
    }
    if let Fitted::Selected { selection, .. } = model {
        detail["variable_selection"] = json!(selection);
    }
    let mut core = model;
    while let Fitted::Selected { fit, .. }
    | Fitted::Calibrated { fit, .. }
    | Fitted::Expanded { fit, .. } = core
    {
        core = fit;
    }
    if let Fitted::Network(net) = core {
        if let Some(info) = net.nnet_diagnostic() {
            detail["nnet"] = info;
        }
    }
    if let Fitted::Trees(tree) | Fitted::ContinuousTrees { tree, .. } = core {
        if let Some((trees, loss)) = tree.gbm_selection() {
            detail["effective_settings"]["tree"]["trees"] = json!(trees);
            detail["gbm_selection"] = json!({"selected_trees":trees,"validation_loss":loss,"inner_folds":p.tree.gbm_cv_folds,"tree_limit":p.tree.trees});
        }
    }
    let fitted = match model {
        Fitted::Selected { fit, .. } => fit.as_ref(),
        inner => inner,
    };
    if let Fitted::Calibrated { curve, .. } = fitted {
        detail["scaling"] = serde_json::to_value(curve)?;
    }
    if let Some(target) = p.prevalence {
        let np = train_y.iter().filter(|&&value| value == 1.).count();
        let (yes, no) =
            sdmflow_engine::calibration::prevalence_weights(np, train_y.len() - np, target)?;
        detail["class_weights"] = json!({"target":target,"positive":yes,"negative":no});
    }
    for (key, y, v) in [
        ("calibration", &train_y, &train_p),
        ("validation", &test_y, &test_p),
        ("evaluation", &eval_y, &eval_p),
    ] {
        let values = measure(y, v)?;
        if !values.is_null() {
            other.insert(
                key.to_owned(),
                serde_json::from_value(values["raw"].clone())?,
            );
        }
        detail[key] = values;
    }
    let folder = if fold == 0 {
        ".".to_string()
    } else {
        format!("folds/RUN{fold}/{algo}")
    };
    if algo == "DNN" {
        let settings = &p.parameters;
        detail["dnn_training"] = json!({"training_rows":train_y.len(),"batch_size":settings.batch_size(true,train_y.len()),
            "sample_sd":settings.dnn_sample_sd,"activation":settings.dnn_activation,"optimizer":settings.dnn_optimizer,
            "learning_rate":settings.learning_rate,"epochs":settings.epochs.unwrap_or(if train_y.len()<300{250}else{80}),
            "seed":p.seed.wrapping_add(fold as u64).max(1)});
    }
    if algo == "DNN" {
        detail["effective_settings"]["parameters"]["batch"] =
            detail["dnn_training"]["batch_size"].clone();
        detail["effective_settings"]["parameters"]["epochs"] =
            detail["dnn_training"]["epochs"].clone();
    }
    if let Fitted::VoteForest(forest) = core {
        if !matches!(algo, "RF" | "RFd") {
            return Err("SDMFLOW_RF_MODEL".into());
        }
        let output = dir.join(&folder);
        fs::create_dir_all(&output)?;
        let mut writer = csv::Writer::from_path(output.join(format!("{algo}_votes.csv")))?;
        let mut header = vec![
            "partition".to_owned(),
            "pixel_id".into(),
            "source_row".into(),
            "tie".into(),
            "raw_probability".into(),
        ];
        header.extend((0..forest.classes()).map(|i| format!("votes_{i}")));
        writer.write_record(header)?;
        let mut ties = 0usize;
        for (row, part) in rows
            .iter()
            .map(|r| {
                (
                    r,
                    if fold > 0 && r.fold == fold {
                        "validation"
                    } else {
                        "calibration"
                    },
                )
            })
            .chain(external.iter().map(|r| (r, "evaluation")))
        {
            let counts = model.class_votes(&row.x).ok_or("SDMFLOW_RF_VOTES")?;
            if counts.iter().sum::<usize>() != p.tree.trees {
                return Err("SDMFLOW_RF_VOTE_COUNT".into());
            }
            let max = counts.iter().max().ok_or("SDMFLOW_RF_VOTES")?;
            let tie = counts.iter().filter(|&n| n == max).count() > 1;
            ties += usize::from(tie);
            let mut line = vec![
                part.to_owned(),
                row.id.to_string(),
                row.source.map(|i| i.to_string()).unwrap_or_default(),
                tie.to_string(),
                if p.binary() {
                    (counts[1] as f64 / p.tree.trees as f64).to_string()
                } else {
                    String::new()
                },
            ];
            line.extend(counts.iter().map(|n| n.to_string()));
            writer.write_record(line)?;
        }
        writer.flush()?;
        detail["forest"] = json!({"classes":forest.classes(),"trees":p.tree.trees,"tied_rows":ties,"balanced_bootstrap":algo=="RFd","seed":p.seed});
    }
    if let Fitted::RegressionForest(rf) = core {
        detail["forest"] =
            json!({"trees":p.tree.trees,"seed":p.seed,"boundary_repairs":rf.boundary_repairs()});
    }
    let mut hash = String::new();
    if fold != 0 {
        let dest = dir.join(&folder);
        let mut cfg = p.clone();
        cfg.models = vec![algo.into()];
        cfg.climate_groups.clear();
        cfg.models_pa.clear();
        cfg.grid.retain(|k, _| k == algo);
        cfg.search.retain(|k, _| k == algo);
        cfg.chosen_members.clear();
        cfg.member_source = "full".into();
        let bundle = Bundle {
            classes: if p.factor() { classes } else { 0 },
            version: 1,
            variables: features.to_vec(),
            names: vec![algo.into()],
            fits: vec![model.clone()],
            selected: vec![0],
            weights: vec![1.],
            cutoffs: vec![cutoff],
            ranges,
            reference: None,
            comparison: None,
        };
        hash = write_model(&dest, &cfg, &bundle, "fold")?;
        let reloaded: Bundle = serde_json::from_reader(std::io::BufReader::new(File::open(
            dest.join("models.json"),
        )?))?;
        let mut w = csv::Writer::from_path(dest.join("predictions.csv"))?;
        w.write_record([
            "partition",
            "pixel_id",
            "source_row",
            "response",
            "prediction",
        ])?;
        for (r, &v) in rows.iter().zip(probs).chain(external.iter().zip(&eval_p)) {
            let s = reloaded.fits[0].predict(&r.x);
            if !s.is_finite() || (v - s).abs() > 1e-10 {
                return Err("SDMFLOW_FOLD_RELOAD".into());
            }
        }
        for (r, &v) in rows.iter().zip(probs) {
            w.serialize((
                if r.fold == fold {
                    "validation"
                } else {
                    "calibration"
                },
                r.id,
                r.source,
                r.y,
                v,
            ))?;
        }
        for (r, &v) in external.iter().zip(&eval_p) {
            w.serialize(("evaluation", r.id, r.source, r.y, v))?;
        }
        w.flush()?;
        fs::write(
            dest.join("metrics.json"),
            serde_json::to_vec_pretty(&detail)?,
        )?;
    }
    Ok((
        Member {
            algo: algo.into(),
            fold,
            position,
            directory: folder,
            hash,
            selection: ranking,
            other,
        },
        detail,
        cutoff,
    ))
}

pub(super) fn checksums(dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut sums = BTreeMap::new();
    for file in [
        "metrics.json",
        "report.html",
        "current/probability.tif",
        "current/prediction.tif",
        "current/predictions.csv",
    ] {
        let p = dir.join(file);
        if p.is_file() {
            sums.insert(file.into(), checksum(&p)?);
        }
    }
    Ok(sums)
}

pub(super) fn json_file(path: &Path) -> Result<serde_json::Value> {
    let m = path.symlink_metadata()?;
    if !m.is_file() || m.len() > 64 * 1024 * 1024 {
        return Err("SDMFLOW_RESULT_SIZE".into());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

// Legacy ensembles and folds stored their input checksums in the enclosing run.
fn parent_audit(dir: &Path, kind: &str) -> Result<(PathBuf, serde_json::Value)> {
    let (depth, folder) = match kind {
        "ensemble" => (2, "ensembles"),
        "fold" => (3, "folds"),
        _ => return Err("SDMFLOW_PARENT_KIND".into()),
    };
    let container = dir
        .ancestors()
        .nth(depth - 1)
        .ok_or("SDMFLOW_PARENT_PATH")?;
    if container.file_name().and_then(|n| n.to_str()) != Some(folder)
        || !container.symlink_metadata()?.is_dir()
    {
        return Err("SDMFLOW_PARENT_PATH".into());
    }
    let root = container.parent().ok_or("SDMFLOW_PARENT_PATH")?;
    for file in ["assembly.json", "audit.json", "batch-audit.json"] {
        let path = root.join(file);
        if path.try_exists()? {
            let audit = json_file(&path)?;
            if audit["status"] == "complete" {
                return Ok((root.to_owned(), audit));
            }
        }
    }
    Err("SDMFLOW_PARENT_AUDIT".into())
}

pub(super) fn checked_template(
    dir: &Path,
    audit: &serde_json::Value,
    template: Option<&Path>,
) -> Result<Option<String>> {
    let Some(file) = template else {
        return Ok(None);
    };
    let project = json_file(&dir.join("project.json"))?;
    let key = project["template"]
        .as_str()
        .ok_or("SDMFLOW_TEMPLATE_PATH")?;
    let parent;
    let source = if audit.get("template_sha256").is_none() && audit["kind"].is_string() {
        parent = parent_audit(dir, audit["kind"].as_str().unwrap())?.1;
        &parent
    } else {
        audit
    };
    let expected = source["template_sha256"]
        .as_str()
        .or_else(|| source["input_sha256"][key].as_str())
        .ok_or("SDMFLOW_TEMPLATE_DIGEST")?;
    let actual = checksum(file)?;
    if expected != actual {
        return Err("SDMFLOW_TEMPLATE_CHANGED".into());
    }
    Ok(Some(actual))
}

pub(super) fn checked_baseline(dir: &Path, audit: &serde_json::Value, key: &str) -> Result<String> {
    let parent;
    let (root, record) = if audit.get("artifacts_sha256").is_none() && audit["kind"] == "ensemble" {
        parent = parent_audit(dir, "ensemble")?;
        (parent.0.as_path(), &parent.1)
    } else {
        (dir, audit)
    };
    let path = root.join("artifacts.json");
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
        return Err("SDMFLOW_ARTIFACT_TYPE".into());
    }
    let bytes = fs::read(path)?;
    if record["artifacts_sha256"] != format!("{:x}", Sha256::digest(&bytes)) {
        return Err("SDMFLOW_ARTIFACT_CHECKSUM".into());
    }
    let manifest: BTreeMap<String, String> = serde_json::from_slice(&bytes)?;
    let file = dir.join(key);
    let relative = file
        .strip_prefix(root)?
        .to_str()
        .ok_or("SDMFLOW_ARTIFACT_PATH")?
        .replace('\\', "/");
    if !dir.join("current").symlink_metadata()?.is_dir() || !file.symlink_metadata()?.is_file() {
        return Err("SDMFLOW_ARTIFACT_TYPE".into());
    }
    let digest = checksum(&file)?;
    if manifest.get(&relative) != Some(&digest) {
        return Err("SDMFLOW_RESULT_CHECKSUM".into());
    }
    Ok(digest)
}

pub fn restore(dir: &Path) -> Result<Option<Summary>> {
    if let Some(check) = Preparation::load(dir)? {
        return Ok(Some(Summary {
            presences: check.presences,
            background: check.records - check.presences,
            metrics: BTreeMap::new(),
            width: 0,
            height: 0,
            preview: Vec::new(),
        }));
    }
    let batch = dir.join("batch-audit.json");
    if batch.is_file() {
        let audit = json_file(&batch)?;
        verify_outputs(dir, &audit)?;
        let runs = dir.join("runs.json");
        if audit["status"] != "complete"
            || audit["project"] != checksum(&dir.join("project.json"))?
            || audit["runs"] != checksum(&runs)?
        {
            return Err("SDMFLOW_BATCH_CHECKSUM".into());
        }
        let index = json_file(&runs)?;
        let rows = index.as_array().ok_or("SDMFLOW_BAD_RUNS")?;
        let last = rows.last().ok_or("SDMFLOW_EMPTY_RUNS")?;
        let (pa, cv) = (
            last["pa"].as_u64().ok_or("SDMFLOW_BAD_PA")?,
            last["cv"].as_u64().ok_or("SDMFLOW_BAD_CV")?,
        );
        let sub = dir.join(format!("PA{pa}_RUN{cv}"));
        if !sub.join("audit.json").is_file() {
            return Err("SDMFLOW_BATCH_INCOMPLETE".into());
        }
        let mut result = single(&sub)?.ok_or("SDMFLOW_NO_RESULT")?;
        for (k, v) in &mut result.metrics {
            let values: Vec<_> = rows
                .iter()
                .filter_map(|r| r["metrics"][k].as_f64())
                .collect();
            *v = (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64);
        }
        return Ok(Some(result));
    }
    single(dir)
}
fn scenario_preview(dir: &Path, view: &mut Summary) -> Result<()> {
    if view.width > 0 || !dir.join("projection/index.json").is_file() {
        return Ok(());
    }
    let info = json_file(&dir.join("projection/index.json"))?;
    for scene in info["scenarios"].as_array().into_iter().flatten() {
        if scene["raster"] != true {
            continue;
        }
        let name = scene["name"].as_str().ok_or("SDMFLOW_PROJECTION_INDEX")?;
        if name != "current" {
            validate_scenario_name(name)?;
        }
        let key = scene["primary"]
            .as_str()
            .ok_or("SDMFLOW_PROJECTION_INDEX")?;
        if !matches!(key, "probability.tif" | "frequency.tif" | "prediction.tif") {
            return Err("SDMFLOW_PROJECTION_INDEX".into());
        }
        let frame = crate::atlas::Viewport::default().read(&dir.join(name).join(key), 480, 256)?;
        view.width = frame.width;
        view.height = frame.height;
        view.preview = frame.pixels;
        break;
    }
    Ok(())
}
fn single(dir: &Path) -> Result<Option<Summary>> {
    let file = dir.join("audit.json");
    if !file.try_exists()? {
        return Ok(None);
    }
    let audit = json_file(&file)?;
    if audit["kind"] == "enmeval" {
        return super::enmeval::restored(dir).map(Some);
    }
    if audit["kind"] == "ensemble" {
        if audit["status"] != "complete"
            || audit["model_sha256"] != checksum(&dir.join("models.json"))?
            || audit["project_sha256"] != checksum(&dir.join("project.json"))?
        {
            return Err("SDMFLOW_ENSEMBLE_CHECKSUM".into());
        }
        verify_outputs(dir, &audit)?;
        let members = json_file(&dir.join("members.json"))?;
        let mut summary = Summary {
            presences: 0,
            background: 0,
            metrics: BTreeMap::new(),
            width: 0,
            height: 0,
            preview: vec![],
        };
        let metric_file = dir.join("metrics.json");
        if metric_file.try_exists()? {
            let data = json_file(&metric_file)?;
            for key in ["evaluation", "validation", "calibration"] {
                if data[key]["raw"].is_object() {
                    summary.metrics = serde_json::from_value(data[key]["raw"].clone())?;
                    break;
                }
            }
        }
        for key in ["frequency.tif", "probability.tif", "prediction.tif"] {
            if key == "frequency.tif" && members["method"] != "EMfreq" {
                continue;
            }
            let file = dir.join("current").join(key);
            if file.is_file() {
                let frame = crate::atlas::Viewport::default().read(&file, 480, 256)?;
                summary.width = frame.width;
                summary.height = frame.height;
                summary.preview = frame.pixels;
                break;
            }
        }
        scenario_preview(dir, &mut summary)?;
        return Ok(Some(summary));
    }
    if audit["summary_sha256"].is_null() {
        return Ok(None);
    }
    verify_outputs(dir, &audit)?;
    let sums: BTreeMap<String, String> = serde_json::from_value(audit["summary_sha256"].clone())?;
    if audit["status"] != "complete"
        || audit["model_sha256"] != checksum(&dir.join("models.json"))?
        || audit["project_sha256"] != checksum(&dir.join("project.json"))?
        || sums != checksums(dir)?
    {
        return Err("SDMFLOW_RESULT_CHECKSUM: 保存的结果发生变化".into());
    }
    let stats = json_file(&dir.join("metrics.json"))?;
    let metrics =
        serde_json::from_value(stats["ensemble"]["descriptive_pooled_scores"]["raw"].clone())?;
    let total = audit["n_observations"]
        .as_u64()
        .ok_or("SDMFLOW_BAD_RESULT_COUNT")? as usize;
    let presences = audit["n_presences"].as_u64().unwrap_or(0) as usize;
    let background = total
        .checked_sub(presences)
        .ok_or("SDMFLOW_BAD_RESULT_COUNT")?;
    let mut view = Summary {
        metrics,
        presences,
        background,
        width: 0,
        height: 0,
        preview: vec![],
    };
    for layer in ["current/probability.tif", "current/prediction.tif"] {
        if sums.contains_key(layer) {
            let frame = crate::atlas::Viewport::default().read(&dir.join(layer), 480, 256)?;
            view.width = frame.width;
            view.height = frame.height;
            view.preview = frame.pixels;
            break;
        }
    }
    scenario_preview(dir, &mut view)?;
    Ok(Some(view))
}

// Verify only files produced by this run. Unrelated user notes remain unrestricted.
pub(super) fn seal(dir: &Path, audit_file: &str, progress: &Progress) -> Result<()> {
    let mut pending = vec![dir.to_owned()];
    let mut items = BTreeMap::new();
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current)? {
            progress.check()?;
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(path);
                continue;
            }
            if !kind.is_file() {
                return Err("SDMFLOW_ARTIFACT_TYPE".into());
            }
            let key = path
                .strip_prefix(dir)?
                .to_str()
                .ok_or("SDMFLOW_ARTIFACT_PATH")?
                .replace('\\', "/");
            if key != audit_file && key != "artifacts.json" {
                items.insert(key, checksum(&path)?);
            }
        }
    }
    let manifest = dir.join("artifacts.json");
    let encoded = serde_json::to_vec_pretty(&items)?;
    if encoded.len() > 64 * 1024 * 1024 {
        return Err("SDMFLOW_RESULT_SIZE".into());
    }
    fs::write(&manifest, encoded)?;
    let path = dir.join(audit_file);
    let mut audit = json_file(&path)?;
    audit["artifacts_sha256"] = json!(checksum(&manifest)?);
    fs::write(path, serde_json::to_vec_pretty(&audit)?)?;
    Ok(())
}
pub(super) fn verify_outputs(dir: &Path, audit: &serde_json::Value) -> Result<()> {
    let path = dir.join("artifacts.json");
    let Some(expected) = audit.get("artifacts_sha256") else {
        if path.try_exists()? {
            return Err("SDMFLOW_ARTIFACT_CHECKSUM".into());
        }
        return Ok(());
    };
    if !path.symlink_metadata()?.is_file() || expected != &checksum(&path)? {
        return Err("SDMFLOW_ARTIFACT_CHECKSUM".into());
    }
    let items: BTreeMap<String, String> = serde_json::from_value(json_file(&path)?)?;
    if items.is_empty() {
        return Err("SDMFLOW_EMPTY_ARTIFACTS".into());
    }
    for (key, digest) in items {
        let mut file = dir.to_owned();
        for part in key.split('/') {
            if matches!(part, "" | "." | "..")
                || part.contains(['\\', ':', '\0'])
                || part.ends_with(['.', ' '])
            {
                return Err("SDMFLOW_ARTIFACT_PATH".into());
            }
            file.push(part);
            let meta = file
                .symlink_metadata()
                .map_err(|_| format!("SDMFLOW_ARTIFACT_MISSING: {key}"))?;
            if meta.is_symlink() {
                return Err("SDMFLOW_ARTIFACT_PATH".into());
            }
        }
        if !file.is_file() || checksum(&file)? != digest {
            return Err(format!("SDMFLOW_RESULT_CHECKSUM: {key}").into());
        }
    }
    Ok(())
}
