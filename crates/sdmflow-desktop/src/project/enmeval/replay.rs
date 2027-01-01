//! Projection consumes a sealed, fitted archive and the new environmental
//! layers only. In particular it never opens the original occurrence file.
use super::*;

fn choose(root: &Path, wanted: &[String], progress: &Progress) -> Result<Vec<(usize, Fit)>> {
    let manifest = fit::verify(root)?;
    let mut selected = wanted.iter().map(String::as_str).collect::<HashSet<_>>();
    if selected.len() != wanted.len() {
        return Err("SDMFLOW_ENM_MEMBER: 候选编号重复".into());
    }
    let mut models = Vec::new();
    for id in 1..=64 {
        progress.check()?;
        let key = format!("ENM{id:03}");
        if !manifest[format!("models/{key}.json")].is_string() {
            continue;
        }
        if !wanted.is_empty() && !selected.remove(key.as_str()) {
            continue;
        }
        models.push((id, fit::read_model(root, id, &manifest)?));
    }
    if !selected.is_empty() || models.is_empty() {
        return Err("SDMFLOW_ENM_MEMBER: 请使用归档中的 ENM001 等模型编号".into());
    }
    Ok(models)
}

pub fn replay(root: &Path, request: &Project, out: &Path, progress: &Progress) -> Result<()> {
    progress.step("ENMeval · 核验归档与投影数据")?;
    if out.try_exists()? {
        return Err("SDMFLOW_OUTPUT_EXISTS".into());
    }
    if (request.layers.is_empty() && request.scenarios.is_empty())
        || request
            .scenarios
            .values()
            .any(|layers| layers.is_empty() || layers.len() > 24)
        || !request.prediction_stacks.is_empty()
        || request.scenarios.len() > 64
        || !matches!(
            request.alignment.as_str(),
            "strict" | "nearest" | "bilinear" | "auto"
        )
    {
        return Err("SDMFLOW_ENM_REPLAY_INPUT: 请选择新的预测变量表或环境栅格".into());
    }
    let models = choose(root, &request.projection_members, progress)?;
    let source: Project = serde_json::from_value(archive::json_file(&root.join("project.json"))?)?;
    let names = &models[0].1.names;
    if models.iter().any(|(_, f)| &f.names != names) {
        return Err("SDMFLOW_ENM_LAYOUT".into());
    }
    let mut options = source.enmeval.ok_or("SDMFLOW_ENM_OPTIONS")?;
    options.predictions = true;
    options.aicc_domain = "none".into();
    options.mess = false;
    options.mess_maps = false;
    options.null_iterations = 0;
    let mut p = Project {
        layers: request.layers.clone(),
        scenarios: request.scenarios.clone(),
        alignment: request.alignment.clone(),
        template: request.template.clone(),
        mask: request.mask.clone(),
        categorical: source.categorical,
        projection_members: request.projection_members.clone(),
        enmeval: Some(options.clone()),
        ..Project::default()
    };
    let inputs = || {
        request
            .layers
            .iter()
            .chain(request.scenarios.values().flatten())
            .chain(&request.template)
            .chain(&request.mask)
            .map(|path| Ok((path.clone(), checksum(path)?)))
            .collect::<Result<BTreeMap<_, _>>>()
    };
    let hashes = inputs()?;
    if table::csv(&p.layers) {
        if p.mask.is_some() || p.template.is_some() {
            return Err("SDMFLOW_ENM_REPLAY_MASK: 表格预测不使用栅格掩膜与模板".into());
        }
        p.observations = p.layers.remove(0);
        p.table_columns = names.clone();
    }
    let work = tempfile::Builder::new()
        .prefix(".partial-enm-projection-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let stage = work.path();
    let maps = maps::publish(&p, names, stage, &models, vec![], None, progress)?;
    if inputs()? != hashes {
        return Err("SDMFLOW_INPUT_CHANGED".into());
    }
    let ids = models
        .iter()
        .map(|(id, _)| format!("ENM{id:03}"))
        .collect::<Vec<_>>();
    write_json(
        stage,
        "enmeval.json",
        &json!({"replay":true,"algorithm":options.algorithm,"output":options.output,
        "models":ids,"variables":names,"maps":maps}),
    )?;
    write_json(
        stage,
        "projection.json",
        &json!({"kind":"enmeval_replay","models":ids,
        "training_archive_sha256":checksum(&root.join("artifacts.json"))?,"input_sha256":hashes}),
    )?;
    archive::seal(stage, "projection.json", progress)?;
    progress.check()?;
    fs::rename(stage, out)?;
    Ok(())
}

pub(in crate::project) fn restored(dir: &Path) -> Result<Summary> {
    let manifest = fit::verify(dir)?;
    if !manifest["enmeval.json"].is_string() || !manifest["project.json"].is_string() {
        return Err("SDMFLOW_ENM_MANIFEST".into());
    }
    let info = archive::json_file(&dir.join("enmeval.json"))?;
    let mut metrics = BTreeMap::new();
    if let Some(best) = info["best"].as_u64() {
        let candidate = info["candidates"]
            .as_array()
            .and_then(|a| a.iter().find(|v| v["id"] == best))
            .ok_or("SDMFLOW_ENM_BEST")?;
        metrics.insert("AICc".into(), candidate["aicc"].as_f64());
        metrics.insert("AUCval".into(), candidate["auc_val"]["avg"].as_f64());
    }
    Ok(Summary {
        presences: info["occurrences"].as_u64().ok_or("SDMFLOW_ENM_SUMMARY")? as usize,
        background: info["background"].as_u64().ok_or("SDMFLOW_ENM_SUMMARY")? as usize,
        metrics,
        width: 0,
        height: 0,
        preview: Vec::new(),
    })
}
