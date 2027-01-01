use super::*;
use thresholds::Thresholds;

#[derive(Clone)]
struct Job {
    id: String,
    dir: PathBuf,
    individual: Option<(String, usize)>,
    default: bool,
}
fn audit(root: &Path) -> Result<(&'static str, Value)> {
    let key = ["batch-audit.json", "assembly.json", "audit.json"]
        .into_iter()
        .find(|v| root.join(v).is_file())
        .ok_or("SDMFLOW_PROJECTION_SOURCE")?;
    let doc = archive::json_file(&root.join(key))?;
    if doc["status"] != "complete" {
        return Err("SDMFLOW_PROJECTION_INCOMPLETE".into());
    }
    if key != "assembly.json"
        && doc[if key == "batch-audit.json" {
            "project"
        } else {
            "project_sha256"
        }] != checksum(&root.join("project.json"))?
    {
        return Err("SDMFLOW_PROJECT_CHECKSUM".into());
    }
    Ok((key, doc))
}
pub fn projection_response(root: &Path) -> Result<String> {
    let (key, doc) = audit(root)?;
    let p = if key == "assembly.json" {
        doc["configuration"].clone()
    } else {
        archive::json_file(&root.join("project.json"))?
    };
    Ok(p["response"].as_str().unwrap_or("presence").into())
}
fn catalog(root: &Path) -> Result<Vec<Job>> {
    let (key, doc) = audit(root)?;
    let mut jobs = vec![];
    let mut runs = vec![];
    if key == "batch-audit.json" {
        let path = root.join("runs.json");
        if doc["runs"] != checksum(&path)? {
            return Err("SDMFLOW_BATCH_CHECKSUM".into());
        }
        let data = archive::json_file(&path)?;
        for r in data.as_array().ok_or("SDMFLOW_BATCH_INDEX")? {
            let pa = r["pa"].as_u64().ok_or("SDMFLOW_BATCH_INDEX")? as usize;
            let cv = r["cv"].as_u64().ok_or("SDMFLOW_BATCH_INDEX")? as usize;
            let id = format!("PA{pa}_RUN{cv}");
            if pa == 0 || cv == 0 || r["directory"] != id {
                return Err("SDMFLOW_BATCH_INDEX".into());
            }
            runs.push((id.clone(), root.join(id), pa, cv));
        }
    } else if key == "audit.json" {
        runs.push(("base".into(), root.to_owned(), 1, 1));
    }
    let reps = runs.iter().map(|(_, _, _, cv)| *cv).max().unwrap_or(1);
    for (id, dir, pa, cv) in runs {
        let (_, a) = audit(&dir)?;
        jobs.push(Job {
            id,
            dir: dir.clone(),
            individual: None,
            default: true,
        });
        if a.get("catalog_sha256").is_none() {
            continue;
        }
        let path = dir.join("catalog.json");
        if a["catalog_sha256"] != checksum(&path)? {
            return Err("SDMFLOW_CATALOG_CHECKSUM".into());
        }
        let c = archive::json_file(&path)?;
        if c["version"] != 1 {
            return Err("SDMFLOW_BAD_CATALOG".into());
        }
        let members: Vec<archive::Member> = serde_json::from_value(c["members"].clone())?;
        for member in members {
            let name = member.id(pa, cv, reps);
            if !member.algo.bytes().all(|c| c.is_ascii_alphanumeric()) {
                return Err("SDMFLOW_BAD_MEMBER".into());
            }
            let (path, individual) = if member.fold == 0 {
                (dir.clone(), Some((member.algo, member.position)))
            } else {
                (
                    dir.join(format!("folds/RUN{}/{}", member.fold, member.algo)),
                    None,
                )
            };
            jobs.push(Job {
                id: name,
                dir: path,
                individual,
                default: false,
            });
        }
    }
    let idx = root.join("ensembles/index.json");
    if idx.is_file() {
        let index = archive::json_file(&idx)?;
        for group in index["groups"].as_array().ok_or("SDMFLOW_GROUP_INDEX")? {
            if group["active"] != true {
                continue;
            }
            let path = group["path"].as_str().ok_or("SDMFLOW_GROUP_PATH")?;
            if path.split('/').any(|s| {
                s.is_empty()
                    || !s
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+'))
            }) {
                return Err("SDMFLOW_GROUP_PATH".into());
            }
            let id = format!("ensembles/{path}");
            jobs.push(Job {
                dir: root.join(&id),
                id,
                individual: None,
                default: key == "assembly.json",
            });
        }
    }
    if jobs.is_empty() || !unique(&jobs.iter().map(|j| &j.id).collect::<Vec<_>>()) {
        return Err("SDMFLOW_BAD_CATALOG".into());
    }
    Ok(jobs)
}
pub fn projection_catalog(root: &Path) -> Result<Vec<String>> {
    Ok(catalog(root)?.into_iter().map(|v| v.id).collect())
}
fn select(root: &Path, settings: &Project) -> Result<Vec<Job>> {
    let jobs = catalog(root)?;
    let ids = &settings.projection_members;
    let chosen = if ids.is_empty() {
        jobs.into_iter().filter(|j| j.default).collect::<Vec<_>>()
    } else {
        ids.iter()
            .map(|id| {
                jobs.iter()
                    .find(|j| j.id == *id)
                    .cloned()
                    .ok_or_else(|| format!("SDMFLOW_PROJECTION_MEMBER: 未找到 {id}"))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?
    };
    if chosen.is_empty() || chosen.len() > 128 {
        return Err("SDMFLOW_PROJECTION_MEMBERS".into());
    }
    Ok(chosen)
}
fn stored(dir: &Path, p: &Project, b: &Bundle, progress: &Progress) -> Result<Thresholds> {
    if !p.binary() {
        return Ok(Thresholds::default());
    }
    let file = dir.join("projection/thresholds.json");
    if file.is_file() {
        let (_, info) = audit(dir)?;
        archive::checked_baseline(dir, &info, "projection/thresholds.json")?;
        return Ok(serde_json::from_value(archive::json_file(&file)?)?);
    }
    let kind = archive::json_file(&dir.join("audit.json"))?;
    if kind["kind"] == "fold" {
        let root = dir.ancestors().nth(3).ok_or("SDMFLOW_FOLD_PATH")?;
        let (_, a) = audit(root)?;
        let rel = dir.join("predictions.csv");
        archive::checked_baseline(
            root,
            &a,
            &rel.strip_prefix(root)?.to_string_lossy().replace('\\', "/"),
        )?;
    } else {
        let src = if kind["kind"] == "ensemble" {
            "group_predictions.csv"
        } else {
            "samples.csv"
        };
        archive::checked_baseline(dir, &kind, src)?;
    }
    thresholds::calibrate(dir, p, b, None, progress)
}
fn restrict(
    p: &mut Project,
    b: &mut Bundle,
    t: &mut Thresholds,
    name: &str,
    i: usize,
) -> Result<()> {
    if b.names.get(i).map(String::as_str) != Some(name) {
        return Err("SDMFLOW_BAD_MEMBER".into());
    }
    b.names = vec![name.into()];
    b.fits = vec![b.fits.swap_remove(i)];
    b.selected = vec![0];
    b.weights = vec![1.];
    b.cutoffs = vec![b.cutoffs.get(i).copied().unwrap_or(p.cutoff)];
    b.comparison = None;
    b.reference = None;
    p.ensemble = if p.factor() { "EMmode" } else { "EMmean" }.into();
    t.members.retain(|k, _| k == name);
    if p.binary() {
        t.ensemble = t
            .members
            .get(name)
            .cloned()
            .ok_or("SDMFLOW_MISSING_CALIBRATION")?
    }
    Ok(())
}
pub(in crate::project) fn finish_forecast(
    dir: &Path,
    p: &mut Project,
    b: &Bundle,
    out: &Path,
    paths: &[PathBuf],
    progress: &Progress,
) -> Result<()> {
    let t = stored(dir, p, b, progress)?;
    p.range_pairs.clear();
    finish(
        p,
        b,
        out,
        &BTreeMap::from([("current".to_string(), paths.to_vec())]),
        &t,
        progress,
    )
}
fn sources_digest(inputs: &Inputs, progress: &Progress) -> Result<BTreeMap<PathBuf, String>> {
    let mut result = BTreeMap::new();
    for path in inputs.values().flatten() {
        progress.check()?;
        if !result.contains_key(path) {
            result.insert(path.clone(), checksum(path)?);
        }
    }
    Ok(result)
}
pub fn project_batch(
    previous: &Path,
    settings: &Project,
    out: &Path,
    progress: &Progress,
) -> Result<Summary> {
    let _precision = execution::numeric_context();
    if !settings.climate_groups.is_empty() {
        return Err(
            "SDMFLOW_CLIMATE_ARCHIVE: 气候不确定性分解需要本次训练及完整单模型环境投影".into(),
        );
    }
    if settings.aoa {
        return Err(
            "SDMFLOW_AOA_ARCHIVE: 模型适用范围需要原始训练数据与折表，仅支持训练时指定环境情景"
                .into(),
        );
    }
    progress.step("读取投影清单并校验已保存模型")?;
    let root = std::path::absolute(previous)?;
    let out = std::path::absolute(out)?;
    if out.try_exists()? {
        return Err("SDMFLOW_OUTPUT_EXISTS".into());
    }
    let parent = out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?;
    if parent.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err("SDMFLOW_OUTPUT_NESTED".into());
    }
    let mut plan = settings.clone();
    plan.response = projection_response(&root)?;
    validate_options(&plan)?;
    let stacks = !plan.prediction_stacks.is_empty();
    let mut inputs = if stacks {
        plan.prediction_stacks.clone()
    } else {
        let mut map = plan.scenarios.clone();
        if map.contains_key("current") {
            return Err("SDMFLOW_SCENARIO_NAME: current".into());
        }
        if !plan.layers.is_empty() {
            map.insert("current".into(), plan.layers.clone());
        }
        map
    };
    if inputs.is_empty() {
        return Err("SDMFLOW_EMPTY_PROJECTION: 请先选择投影图层或已有预测".into());
    }
    for path in inputs.values_mut().flatten() {
        *path = std::path::absolute(&*path)?;
    }
    validate_names(&inputs)?;
    check_pairs(&plan, &inputs)?;
    let jobs = select(&root, &plan)?;
    let (audit_key, doc) = audit(&root)?;
    let root_sha = checksum(&root.join(audit_key))?;
    archive::verify_outputs(&root, &doc)?;
    let digests = sources_digest(&inputs, progress)?;
    let stage = tempfile::Builder::new()
        .prefix(".partial-projection-")
        .tempdir_in(parent)?;
    let dir = stage.path();
    let mut tasks = vec![];
    let mut views: Option<Preview> = None;
    let mut records = vec![];
    for (i, job) in jobs.iter().enumerate() {
        progress.step(format!("投影任务 {} / {}  {}", i + 1, jobs.len(), job.id))?;
        let (mut p, mut b, audit) = load_bundle(&job.dir)?;
        if p.response != plan.response {
            return Err("SDMFLOW_MEMBER_RESPONSE".into());
        }
        let model_sha = audit["model_sha256"].clone();
        let mut t = stored(&job.dir, &p, &b, progress)?;
        if let Some((name, j)) = &job.individual {
            restrict(&mut p, &mut b, &mut t, name, *j)?;
        }
        p.ensemble_na_rm = stacks && plan.ensemble_na_rm;
        p.projection_on_0_1000 = plan.projection_on_0_1000;
        p.projection_digits = plan.projection_digits;
        p.binary_metrics = plan.binary_metrics.clone();
        p.filter_metrics = plan.filter_metrics.clone();
        p.range_pairs = plan.range_pairs.clone();
        p.mask = None;
        p.priority_masks.clear();
        p.bias_layer = None;
        let template = if stacks || inputs.values().all(|v| table::csv(v)) {
            p.template = None;
            None
        } else {
            archive::checked_template(&job.dir, &audit, p.template.as_deref())?
        };
        if stacks {
            p.alignment = "strict".into();
            p.categorical.clear();
            if p.factor() && b.classes == 0 {
                let (file, col) = if audit["kind"] == "fold" {
                    ("predictions.csv", 3)
                } else if audit["kind"] == "ensemble" {
                    ("group_predictions.csv", 3)
                } else {
                    ("samples.csv", 4)
                };
                let mut r = csv::Reader::from_path(job.dir.join(file))?;
                for row in r.records() {
                    let row = row?;
                    if col == 3 && row.get(0) != Some("calibration") {
                        continue;
                    }
                    let value = row.get(col).ok_or("SDMFLOW_SAMPLE_ROW")?.parse::<f64>()?;
                    if !(0.0..64.).contains(&value) {
                        return Err("SDMFLOW_CLASSES".into());
                    }
                    b.classes = b.classes.max(value as usize + 1);
                }
                if b.classes == 0 {
                    return Err("SDMFLOW_STACK_CLASSES: 旧归档没有足够的类别信息".into());
                }
            }
        }
        // 多个折、多个运行可以有同名算法。共享预测栈时必须按已保存的成员编号取值。
        let stack_names = if !stacks {
            b.names.clone()
        } else if audit["kind"] == "ensemble" {
            // 早期 PA 分组显示名含 RUN 序号，可能与同名折编号完全相同。
            let members = archive::json_file(&job.dir.join("members.json"))?;
            if let Some(raw) = members.get("member_ids") {
                let ids: Vec<String> = serde_json::from_value(raw.clone())?;
                if members["members"] != json!(b.names)
                    || ids.len() != b.names.len()
                    || !unique(&ids)
                    || ids.iter().zip(&b.names).any(|(id, name)| {
                        !id.starts_with("PA")
                            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                            || id.rsplit('_').next() != name.rsplit('_').next()
                            || !id.contains("_allRun_")
                    })
                {
                    return Err("SDMFLOW_STACK_MEMBER_IDS".into());
                }
                if jobs.len() == 1
                    && inputs.values().all(|paths| {
                        if table::csv(paths) {
                            csv::Reader::from_path(&paths[0])
                                .and_then(|mut r| r.headers().cloned())
                                .is_ok_and(|h| {
                                    b.names
                                        .iter()
                                        .all(|n| h.iter().any(|k| k.eq_ignore_ascii_case(n)))
                                        && !ids
                                            .iter()
                                            .any(|n| h.iter().any(|k| k.eq_ignore_ascii_case(n)))
                                })
                        } else {
                            sorted(paths, &b.names, true).is_ok()
                                && !paths.iter().any(|p| {
                                    ids.iter().any(|id| {
                                        p.file_stem().and_then(|s| s.to_str()) == Some(id)
                                    })
                                })
                        }
                    })
                {
                    b.names.clone()
                } else {
                    ids
                }
            } else if members["basis"] == "full_refits" && jobs.len() > 1 {
                return Err("SDMFLOW_STACK_MEMBER_IDS: 旧分组缺少规范成员编号，请单独投影".into());
            } else {
                b.names.clone()
            }
        } else if jobs.len() == 1 {
            b.names.clone()
        } else if job.individual.is_some() || audit["kind"] == "fold" {
            vec![job.id.clone()]
        } else {
            let (pa, cv) = job.id.split_once("_RUN").unwrap_or(("PA1", "1"));
            let many = doc.get("runs").is_some()
                && archive::json_file(&root.join("runs.json"))?
                    .as_array()
                    .is_some_and(|v| v.iter().any(|r| r["cv"].as_u64().unwrap_or(0) > 1));
            let prefix = if many {
                format!("{pa}_CV{cv}")
            } else {
                pa.into()
            };
            b.names
                .iter()
                .map(|n| format!("{prefix}_allRun_{n}"))
                .collect()
        };
        let rel = format!("jobs/J{:03}", i + 1);
        let dest = dir.join(&rel);
        fs::create_dir_all(&dest)?;
        for (key, paths) in &inputs {
            progress.step(format!("{} · 情景 {key}", job.id))?;
            let files = sorted(
                paths,
                if stacks { &stack_names } else { &b.variables },
                stacks,
            )?;
            let dest = dest.join(key);
            let view = if !stacks {
                project(&p, &b, &files, &dest, None, progress)?
            } else if table::csv(&files) {
                table::render(&p, &b, &files[0], &dest, progress, Some(&stack_names))?
            } else {
                render_grid(&p, &b, &files, &dest, None, progress, true)?
            };
            if views
                .as_ref()
                .is_none_or(|old| view.width > 0 && (old.width == 0 || key == "current"))
            {
                views = Some(view);
            }
        }
        finish(&p, &b, &dest, &inputs, &t, progress)?;
        if checksum(&job.dir.join("models.json"))? != model_sha
            || checksum(&job.dir.join("project.json"))? != audit["project_sha256"]
            || template != p.template.as_deref().map(checksum).transpose()?
        {
            return Err("SDMFLOW_SOURCE_CHANGED".into());
        }
        records.push(json!({"id":job.id,"path":rel,"members":b.names,"model_sha256":model_sha,"project_sha256":audit["project_sha256"],"template_sha256":template,"method":p.ensemble,"stack_columns":stacks.then_some(&stack_names),"ensemble_na_rm":p.ensemble_na_rm,"cutoff":p.cutoff,"weights":b.reference.as_ref().unwrap_or(&b.weights),"selected":b.selected}));
        tasks.push((job.id.clone(), rel));
    }
    summary(dir, &tasks)?;
    if root_sha != checksum(&root.join(audit_key))? || digests != sources_digest(&inputs, progress)?
    {
        return Err("SDMFLOW_SOURCE_CHANGED".into());
    }
    let mut report = json!({"status":"complete","source":root,"audit_sha256":root_sha,"inputs":inputs,"sha256":digests,"prediction_stacks":stacks,"ensemble_na_rm":stacks&&plan.ensemble_na_rm,"jobs":records,"binary_metrics":plan.binary_metrics,"filter_metrics":plan.filter_metrics,"range_pairs":plan.range_pairs});
    if plan.projection_on_0_1000 || plan.projection_digits.is_some() {
        report["projection_on_0_1000"] = json!(plan.projection_on_0_1000);
        report["projection_digits"] = json!(plan.projection_digits);
    }
    save(&dir.join("projection.json"), &report)?;
    archive::seal(dir, "projection.json", progress)?;
    progress.check()?;
    let v = views.ok_or("SDMFLOW_EMPTY_PROJECTION")?;
    fs::rename(dir, &out)?;
    Ok(Summary {
        presences: 0,
        background: 0,
        metrics: BTreeMap::new(),
        width: v.width,
        height: v.height,
        preview: v.colors,
    })
}
