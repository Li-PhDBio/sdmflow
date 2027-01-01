//! Fold-only evaluation. The run directory is deliberately not a model bundle.
//! Each child fold is a normal, checked model that can be selected explicitly.
use super::*;
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FoldEvaluation {
    pub kind: String,
    pub status: String,
    pub species: String,
    pub records: usize,
    pub held_out: usize,
    pub training_only: usize,
    #[serde(default)]
    pub excluded_by_mask: usize,
    pub evaluation_rows: usize,
    pub folds: usize,
    pub fits: usize,
    pub reused_folds: usize,
    pub full_refit: bool,
    pub algorithms: Vec<String>,
    pub execution: Value,
}

impl FoldEvaluation {
    /// Reopen a verified evaluation without making it look like a full-data fit.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        let file = dir.join("validation.json");
        if !file.try_exists()? {
            return Ok(None);
        }
        let doc = archive::json_file(&file)?;
        let info: Self = serde_json::from_value(doc.clone())?;
        if info.kind != "validate"
            || info.status != "complete"
            || info.full_refit
            || dir.join("models.json").try_exists()?
            || info
                .records
                .checked_sub(info.held_out)
                .and_then(|n| n.checked_sub(info.excluded_by_mask))
                != Some(info.training_only)
            || info.algorithms.len().checked_mul(info.folds) != Some(info.fits)
            || info.fits == 0
            || info.execution["jobs"] != info.fits
            || !doc["artifacts_sha256"].is_string()
            || doc["catalog_sha256"] != checksum(&dir.join("catalog.json"))?
            || doc["project_sha256"] != checksum(&dir.join("project.json"))?
        {
            return Err("SDMFLOW_VALIDATE_INTEGRITY: 仅验证结果清单不一致".into());
        }
        archive::verify_outputs(dir, &doc)?;
        Ok(Some(info))
    }
}

fn plan(p: &Project) -> Result<Project> {
    if p.pa_repetitions != 1 || p.cv_repetitions != 1 || !p.models_pa.is_empty() {
        return Err(
            "SDMFLOW_VALIDATE_REPETITIONS: 仅验证支持单组 PA 与一次分折，请分开提交".into(),
        );
    }
    if p.wants_blends() || p.min_auc.is_some() || p.group_diagnostics.is_some() {
        return Err("SDMFLOW_VALIDATE_ENSEMBLE: 仅验证不计算集合，请清空成员筛选和集合规则".into());
    }
    if p.aoa
        || !p.climate_groups.is_empty()
        || !p.scenarios.is_empty()
        || !p.prediction_stacks.is_empty()
        || !p.projection_members.is_empty()
        || !p.range_pairs.is_empty()
        || !p.binary_metrics.is_empty()
        || !p.filter_metrics.is_empty()
    {
        return Err(
            "SDMFLOW_VALIDATE_PROJECTION: 仅验证不投影，请移除情景、额外阈值、AOA 和变化配对"
                .into(),
        );
    }
    p.validate()?;
    let mut job = p.clone();
    portable::absolute_inputs(&mut job)?;
    if splits::count(&job)? != 1 {
        return Err("SDMFLOW_VALIDATE_REPETITIONS: 当前划分将产生多次验证，请指定单个划分".into());
    }
    let column = job.cv_column;
    splits::resolve(&mut job, column);
    background::resolve(&mut job);
    job.validate()?;
    Ok(job)
}

pub fn evaluate_folds(p: &Project, out: &Path, progress: &Progress) -> Result<FoldEvaluation> {
    let _precision = execution::numeric_context();
    progress.step("仅验证 · 核对输入和验证方案")?;
    if out.try_exists()? {
        return Err("SDMFLOW_OUTPUT_EXISTS".into());
    }
    let out = std::path::absolute(out)?;
    let p = plan(p)?;
    let species = splits::check_input(&p)?;
    let hashes = sources(&p)?;
    let data = collect_samples(&p, progress)?;
    data.design.check(&p, &data.names, &data.rows, data.k)?;
    background::check_levels(&p, &data.names, &data.rows, &data.external)?;
    let stage = tempfile::Builder::new()
        .prefix(".partial-validate-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let root = stage.path();
    let cache = Cache::new(&out, &p, &hashes)?;
    let (jobs, execution) = fit(&p, &data, root, &cache, progress)?;
    let held_out = data.rows.iter().filter(|r| r.fold > 0).count();
    let info = FoldEvaluation {
        kind: "validate".into(),
        status: "complete".into(),
        species,
        records: data.rows.len(),
        held_out,
        training_only: data.rows.len() - held_out - data.design.masked,
        excluded_by_mask: data.design.masked,
        evaluation_rows: data.external.len(),
        folds: data.k,
        fits: jobs.len(),
        reused_folds: progress.reused.load(Ordering::Relaxed),
        full_refit: false,
        algorithms: p.models.clone(),
        execution: serde_json::to_value(execution)?,
    };
    progress.step("仅验证 · 汇总折外预测并校验归档")?;
    outputs(&p, &data, &jobs, &info, root, progress)?;
    if hashes != sources(&p)? {
        return Err("SDMFLOW_SOURCE_CHANGED".into());
    }
    let mut audit = serde_json::to_value(&info)?;
    audit["input_sha256"] = json!(hashes);
    audit["excluded"] = json!(data.dropped);
    audit["excluded_evaluation"] = json!(data.excluded_tests);
    export_exclusions(root, &data.dropped, &data.excluded_tests)?;
    audit["project_sha256"] = json!(checksum(&root.join("project.json"))?);
    audit["catalog_sha256"] = json!(checksum(&root.join("catalog.json"))?);
    fs::write(
        root.join("validation.json"),
        serde_json::to_vec_pretty(&audit)?,
    )?;
    archive::seal(root, "validation.json", progress)?;
    progress.check()?;
    if out.try_exists()? {
        return Err("SDMFLOW_OUTPUT_EXISTS".into());
    }
    fs::rename(root, out)?;
    Ok(info)
}

fn fit(
    p: &Project,
    data: &PreparedData,
    root: &Path,
    cache: &Cache,
    progress: &Progress,
) -> Result<(Vec<Finished>, execution::Plan)> {
    let mut execution = execution::Plan::folds_only(p, data.rows.len(), data.names.len(), data.k);
    let prediction_rows = (data.rows.len() + data.external.len()).saturating_mul(execution.jobs);
    if prediction_rows.saturating_mul(96) > 128 * 1024usize.pow(3) {
        return Err("SDMFLOW_VALIDATE_SIZE: 分折预测表预计超过 128 GiB".into());
    }
    let configs: Vec<_> = p.models.iter().map(|name| p.options_for(name)).collect();
    let work = Training {
        stage: root,
        rows: &data.rows,
        external: &data.external,
        features: &data.names,
        units: spatial_cv::tuning_units(p, &data.rows)?,
        classes: class_count(p, &data.rows),
        cache,
        progress,
    };
    progress.reused.store(0, Ordering::Relaxed);
    progress.reused_full.store(0, Ordering::Relaxed);
    let jobs = execution::ordered(p, &mut execution, data.k, progress, |id, fold| {
        if fold == 0 {
            return Err("SDMFLOW_VALIDATE_REFIT".into());
        }
        work.task(&configs[id], &p.models[id], id, fold, &data.design)
    })?;
    if execution.jobs != jobs.len() || jobs.is_empty() {
        return Err("SDMFLOW_JOB_MISSING".into());
    }
    Ok((jobs, execution))
}

fn class_count(p: &Project, rows: &[Record]) -> usize {
    if p.factor() {
        rows.iter().map(|r| r.y as usize).max().unwrap_or(0) + 1
    } else {
        2
    }
}

fn collect_oof(rows: &[Record], algo: &str, group: &[Finished]) -> Result<Vec<f64>> {
    let mut scores = vec![f64::NAN; rows.len()];
    for (fold, job) in group.iter().enumerate() {
        let Payload::Held(values) = &job.payload else {
            return Err("SDMFLOW_VALIDATE_REFIT".into());
        };
        if job.member.fold != fold + 1 || job.member.algo != algo {
            return Err("SDMFLOW_JOB_ORDER".into());
        }
        for &(i, score) in values {
            if rows[i].fold != fold + 1 || scores[i].is_finite() || !score.is_finite() {
                return Err("SDMFLOW_VALIDATE_OOF".into());
            }
            scores[i] = score;
        }
    }
    if rows
        .iter()
        .zip(&scores)
        .any(|(r, s)| (r.fold > 0) != s.is_finite())
    {
        return Err("SDMFLOW_VALIDATE_OOF".into());
    }
    Ok(scores)
}

fn outputs(
    p: &Project,
    data: &PreparedData,
    jobs: &[Finished],
    info: &FoldEvaluation,
    root: &Path,
    progress: &Progress,
) -> Result<()> {
    let mut report = json!({});
    let mut columns = Vec::new();
    let labels: Vec<_> = data
        .rows
        .iter()
        .filter(|r| r.fold > 0)
        .map(|r| r.y)
        .collect();
    let classes = class_count(p, &data.rows);
    for (algo, group) in p.models.iter().zip(jobs.chunks_exact(data.k)) {
        progress.check()?;
        let scores = collect_oof(&data.rows, algo, group)?;
        let held: Vec<_> = scores.iter().copied().filter(|s| s.is_finite()).collect();
        let pooled = p.measure(&labels, &held, classes)?;
        let folds: Vec<_> = group.iter().map(|j| &j.details).collect();
        let tuning: Vec<_> = group.iter().filter_map(|j| j.choice.as_ref()).collect();
        report[algo] =
            json!({"folds":folds,"tuning":tuning,"out_of_fold":pooled,"n_held_out":held.len()});
        columns.push(scores);
    }
    screening::export(
        root,
        p,
        &data.names,
        &data.rows,
        data.k,
        false,
        &data.design,
    )?;
    samples(root, p, &data.rows, &columns, progress)?;
    data.design
        .write_validation(root, p, &data.rows, data.k, progress)?;
    data.env_audit.write(root)?;
    background::write_rows(root, &data.rows, p, &data.protected)?;
    let members: Vec<_> = jobs.iter().map(|j| &j.member).collect();
    fs::write(root.join("project.json"), serde_json::to_vec_pretty(p)?)?;
    fs::write(
        root.join("catalog.json"),
        serde_json::to_vec_pretty(&json!({"version":1,"kind":"validate","members":members}))?,
    )?;
    fs::write(
        root.join("metrics.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    tables(root, p, data, jobs, &report, progress)?;
    summary(root, p, info, &report)?;
    convergence::training(root, &report)
}

fn samples(
    root: &Path,
    p: &Project,
    rows: &[Record],
    columns: &[Vec<f64>],
    progress: &Progress,
) -> Result<()> {
    let mut out = csv::Writer::from_path(root.join("samples.csv"))?;
    let mut header = vec![
        "pixel_id".to_string(),
        "source_row".into(),
        "response".into(),
        "fold".into(),
    ];
    header.extend(p.models.iter().map(|a| format!("oof_{a}")));
    out.write_record(header)?;
    for (i, row) in rows.iter().enumerate() {
        if i % 1024 == 0 {
            progress.check()?;
        }
        let mut record = vec![
            row.id.to_string(),
            row.source.map(|v| v.to_string()).unwrap_or_default(),
            row.y.to_string(),
            row.fold.to_string(),
        ];
        record.extend(columns.iter().map(|column| {
            if row.fold > 0 {
                column[i].to_string()
            } else {
                String::new()
            }
        }));
        out.write_record(record)?;
    }
    out.flush()?;
    Ok(())
}

fn export_scores(
    table: &mut csv::Writer<File>,
    algo: &str,
    run: &str,
    partition: &str,
    scores: &Value,
    n: usize,
) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    for (metric, value) in scores["raw"].as_object().ok_or("SDMFLOW_MISSING_METRICS")? {
        let cutoff = match metric.as_str() {
            "MPA" => scores["mpa_cutoff"].as_f64(),
            "AUCroc" | "AUCprg" | "BOYCE" => None,
            _ => scores["cutoff"].as_f64(),
        };
        table.serialize((
            algo,
            run,
            partition,
            metric,
            value.as_f64(),
            scores["biomod"][metric].as_f64(),
            cutoff,
            n,
        ))?;
    }
    Ok(())
}

fn tables(
    root: &Path,
    p: &Project,
    data: &PreparedData,
    jobs: &[Finished],
    report: &Value,
    progress: &Progress,
) -> Result<()> {
    let mut scores = csv::Writer::from_path(root.join("evaluations.csv"))?;
    scores.write_record([
        "model",
        "run",
        "partition",
        "metric",
        "raw",
        "biomod_score",
        "cutoff",
        "n",
    ])?;
    let mut fits = csv::Writer::from_path(root.join("fitted_models.csv"))?;
    fits.write_record([
        "model",
        "run",
        "training_n",
        "validation_n",
        "evaluation_n",
        "model_path",
        "prediction_path",
        "threshold",
        "selected_parameter",
    ])?;
    let mut vars = csv::Writer::from_path(root.join("permutation.csv"))?;
    vars.write_record([
        "model",
        "run",
        "variable",
        "replicate",
        "one_minus_correlation",
        "scope",
    ])?;
    for job in jobs {
        progress.check()?;
        let member = &job.member;
        let algo = &member.algo;
        let run = format!("RUN{}", member.fold);
        let detail = &job.details;
        for (partition, n) in [
            ("calibration", "n_train"),
            ("validation", "n_test"),
            ("evaluation", "n_evaluation"),
        ] {
            let count = detail[n].as_u64().ok_or("SDMFLOW_MISSING_METRICS")? as usize;
            export_scores(
                &mut scores,
                algo,
                &run,
                partition,
                &detail[partition],
                count,
            )?;
        }
        fits.serialize((
            algo,
            &run,
            detail["n_train"].as_u64(),
            detail["n_test"].as_u64(),
            detail["n_evaluation"].as_u64(),
            format!("{}/models.json", member.directory),
            format!("{}/predictions.csv", member.directory),
            detail["training_cutoff"].as_f64(),
            job.choice.as_ref().map(|c| c["chosen"].to_string()),
        ))?;
        for (i, value) in job.importance.iter().enumerate() {
            let name = &data.names[i / p.importance_reps];
            if !p.permute(algo, name) {
                continue;
            }
            vars.serialize((
                algo,
                &run,
                name,
                1 + i % p.importance_reps,
                value,
                "retained_rows",
            ))?;
        }
    }
    for algo in &p.models {
        let record = &report[algo];
        let n = record["n_held_out"]
            .as_u64()
            .ok_or("SDMFLOW_MISSING_METRICS")? as usize;
        export_scores(
            &mut scores,
            algo,
            "pooled",
            "out_of_fold",
            &record["out_of_fold"],
            n,
        )?;
    }
    fits.flush()?;
    scores.flush()?;
    vars.flush()?;
    Ok(())
}

fn summary(root: &Path, p: &Project, info: &FoldEvaluation, metrics: &Value) -> Result<()> {
    use std::fmt::Write as _;
    let species = figures::esc(&info.species);
    let (key1, key2) = p.keys();
    let mut html = format!(
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline'"><title>分折验证</title><style>{}</style>
        <header><h1>{species} · 仅分折验证</h1><p>{} 折 · {} 个折模型 · 复用 {} 个。没有全量拟合、集合或地图。</p></header>
        <section><h2>折外汇总</h2><p>保留 {} 条记录，{} 条有留出预测。{} 条仅训练，{} 条外部评估记录另列，不参与汇总。</p>
        <table><tr><th>模型</th><th>{key1}</th><th>{key2}</th></tr>"#,
        figures::CSS,
        info.folds,
        info.fits,
        info.reused_folds,
        info.records,
        info.held_out,
        info.training_only,
        info.evaluation_rows
    );
    for algo in &info.algorithms {
        let raw = &metrics[algo]["out_of_fold"]["raw"];
        let value = |key: &str| {
            raw[key]
                .as_f64()
                .map_or_else(|| "未定义".to_owned(), |v| format!("{v:.5}"))
        };
        write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
            figures::esc(algo),
            value(key1),
            value(key2)
        )?;
    }
    html.push_str("</table>");
    if p.binary() {
        write!(
            html,
            "<p>汇总按工程截断值 {} 计算。各折单独评分采用对应折记录的阈值。</p>",
            p.cutoff
        )?;
    }
    html.push_str(r#"<p>置换重要性按折模型在全部保留记录上计算，不作为独立检验。</p>
        <p><a href="samples.csv">折外逐行预测</a> · <a href="evaluations.csv">各分区评分</a> · <a href="permutation.csv">置换结果</a> · <a href="fitted_models.csv">折模型明细</a> · <a href="metrics.json">参数与诊断</a> · <a href="catalog.json">归档清单</a></p></section></html>"#);
    fs::write(root.join("report.html"), html)?;
    Ok(())
}
