//! Outer holdout rows are excluded before building the inner design.
use super::*;
use serde_json::Value;
pub(super) mod choice;

fn choices(p: &Project, algo: &str) -> Result<Vec<Value>> {
    if let Some(space) = p.search.get(algo) {
        return Ok(space.choices(p.seed));
    }
    let defaults = match algo {
        "GLM" => vec![0.01, 0.1, 1., 10.],
        "SRE" => vec![0., 0.025, 0.05, 0.1],
        "CTA" => vec![0.001, 0.01, 0.05],
        "GBM" => vec![1., 2., 4.],
        "RF" | "RFd" | "XGBOOST" => vec![3., 6., 10.],
        "GAM" => vec![0.1, 1., 10.],
        "MARS" | "FDA" => vec![0.5, 1.5, 3.],
        "MAXENT" | "MAXNET" => vec![0.5, 1., 2.],
        "ANN" => vec![2., 6., 12.],
        "DNN" => vec![8., 16., 32.],
        _ => return Err("未知调参算法".into()),
    };
    let values = p.grid.get(algo).unwrap_or(&defaults);
    Ok(values.iter().map(|v| json!(v)).collect())
}

struct Inner {
    rows: Vec<Record>,
    labels: Vec<f64>,
    groups: usize,
    folds: usize,
    seed: u64,
    strategy: &'static str,
    assignment: Option<Value>,
}

fn split(work: &Training<'_>, p: &Project, algo: &str, excluded: usize) -> Result<Inner> {
    let mut rows = Vec::new();
    let mut ids = Vec::new();
    for (i, row) in work.rows.iter().enumerate() {
        if excluded != 0 && row.fold == excluded {
            continue;
        }
        rows.push(row.clone());
        if let Some(units) = &work.units {
            ids.push(units[i]);
        }
    }
    let labels: Vec<_> = rows.iter().map(|r| r.y).collect();
    let stratified = p.factor() || p.binary();
    let groups = if stratified {
        1 + labels.iter().map(|&y| y as usize).max().unwrap_or(0)
    } else {
        1
    };
    let mut counts = vec![0usize; groups];
    for &y in &labels {
        counts[if groups == 1 { 0 } else { y as usize }] += 1;
    }
    let mut cfg = p.clone();
    cfg.folds = fold_count(
        p,
        algo,
        excluded,
        counts.into_iter().min().unwrap_or(0),
        &ids,
    )?;
    cfg.seed = p.seed.wrapping_add(31 * excluded as u64).max(1);
    let (strategy, assignment) = if ids.is_empty() {
        cfg.cv = "kfold".into();
        folds(&cfg, work.features, &mut rows)?;
        (
            if stratified {
                "stratified_kfold"
            } else {
                "kfold"
            },
            None,
        )
    } else {
        spatial_cv::inner_folds(&cfg, &mut rows, &ids)
            .map_err(|e| format!("SDMFLOW_TUNING_PARTITION: {algo} 外折 {excluded}，{e}"))?;
        let detail = write_assignment(work, algo, excluded, &rows, &ids)?;
        (
            if cfg.cv_group.is_some() {
                "group"
            } else {
                "grid"
            },
            Some(detail),
        )
    };
    Ok(Inner {
        rows,
        labels,
        groups,
        folds: cfg.folds,
        seed: cfg.seed,
        strategy,
        assignment,
    })
}

fn fold_count(
    p: &Project,
    algo: &str,
    excluded: usize,
    smallest: usize,
    units: &[usize],
) -> Result<usize> {
    let specified = p.search.get(algo).map(|s| s.folds);
    let mut folds = specified.unwrap_or_else(|| 3.min(smallest));
    if !units.is_empty() {
        let n = units.iter().collect::<HashSet<_>>().len();
        if specified.is_none() {
            folds = folds.min(n);
        }
        if n < 2 || folds > n {
            return Err(format!("SDMFLOW_TUNING_GROUP_COUNT: {algo} 外折 {excluded} 训练部分仅剩 {n} 组，无法划分 {folds} 个独立内折").into());
        }
    }
    if smallest < 2 || folds > smallest {
        return Err(format!(
            "SDMFLOW_TUNING_FOLDS: {algo} 外折 {excluded} 最少组仅 {smallest} 条，无法完成内层验证"
        )
        .into());
    }
    Ok(folds)
}

fn write_assignment(
    work: &Training<'_>,
    algo: &str,
    excluded: usize,
    rows: &[Record],
    units: &[usize],
) -> Result<Value> {
    let name = format!("inner_{algo}_RUN{excluded}.csv");
    let path = work.stage.join(&name);
    let mut writer = csv::Writer::from_path(&path)?;
    writer.write_record(["pixel_id", "source_row", "unit_id", "validation_fold"])?;
    for (i, (row, &unit)) in rows.iter().zip(units).enumerate() {
        if i % 1024 == 0 {
            work.progress.check()?;
        }
        writer.serialize((row.id, row.source, unit, row.fold))?;
    }
    writer.flush()?;
    drop(writer);
    Ok(json!({"csv":name,"sha256":checksum(&path)?,"rows":rows.len()}))
}

// A cache hit must reproduce the same immutable unit and fold assignment.
pub(super) fn restore_assignment(
    work: &Training<'_>,
    p: &Project,
    algo: &str,
    fold: usize,
    cached: Option<&Value>,
) -> Result<()> {
    let current = split(work, p, algo, fold)?.assignment;
    if current.as_ref() != cached.and_then(|v| v.get("inner_assignment")) {
        return Err("SDMFLOW_TUNING_ASSIGNMENT_MISMATCH: 缓存内折记录与当前分组不一致".into());
    }
    Ok(())
}

fn direction(metric: &str) -> &'static str {
    match metric {
        "RMSE" | "MSE" | "MAE" | "Max_error" | "FAR" | "POFD" => "minimize",
        "BIAS" => "target_one",
        _ => "maximize",
    }
}

fn merit(metric: &str, score: f64) -> f64 {
    match direction(metric) {
        "minimize" => -score,
        "target_one" => -(score - 1.).abs(),
        _ => score,
    }
}

impl Inner {
    fn fold_score(&self, cfg: &Project, held: &[f64], fold: usize, metric: &str) -> Value {
        let (y, scores): (Vec<_>, Vec<_>) = self
            .rows
            .iter()
            .zip(held)
            .filter(|(r, _)| r.fold == fold)
            .map(|(r, &score)| (r.y, score))
            .unzip();
        let score = cfg
            .measure(&y, &scores, self.groups)
            .ok()
            .and_then(|v| v["raw"][metric].as_f64());
        json!({"training":self.rows.len()-y.len(),"validation":y.len(),"score":score})
    }

    fn evaluate(
        &self,
        work: &Training<'_>,
        cfg: &Project,
        algo: &str,
        metric: &str,
        entry: &mut Value,
    ) -> Result<f64> {
        let named = entry["value"].is_object();
        let mut held = vec![f64::NAN; self.rows.len()];
        let mut stops = Vec::new();
        let mut inner = Vec::new();
        for fold in 1..=self.folds {
            let seed = if matches!(algo, "RF" | "RFd") && cfg.tree.rf_reference {
                self.seed
            } else {
                self.seed.wrapping_add(fold as u64)
            };
            let model = work
                .fit_one(cfg, algo, &self.rows, fold, seed)
                .map_err(|err| {
                    if named {
                        entry["inner"] = Value::Array(std::mem::take(&mut inner));
                        entry["failed_fold"] = json!(fold);
                    }
                    format!("内折 {fold}: {err}")
                })?;
            if let Some(stat) = convergence::diagnostic(&model) {
                stops.push(json!({"fold":fold,"status":stat}));
            }
            for (r, v) in self
                .rows
                .iter()
                .zip(&mut held)
                .filter(|(r, _)| r.fold == fold)
            {
                *v = model.predict(&r.x);
            }
            if named {
                let mut score = self.fold_score(cfg, &held, fold, metric);
                score["fold"] = json!(fold);
                score["seed"] = json!(seed);
                inner.push(score);
            }
        }
        if named {
            entry["inner"] = Value::Array(inner);
        }
        if !stops.is_empty() {
            entry["convergence"] = Value::Array(stops);
        }
        cfg.measure(&self.labels, &held, self.groups)?["raw"][metric]
            .as_f64()
            .ok_or_else(|| format!("SDMFLOW_TUNING_UNDEFINED: {metric} 无法计算").into())
    }
}

pub(super) fn calibrate(
    work: &Training<'_>,
    p: &Project,
    algo: &str,
    excluded: usize,
) -> Result<(Project, Value)> {
    let inner = split(work, p, algo, excluded)?;
    let metric = p.tuning_metric.as_deref().unwrap_or(p.keys().0);
    let mut candidates = Vec::new();
    let mut best = None;
    let mut quality = f64::NEG_INFINITY;
    for value in choices(p, algo)? {
        work.progress
            .step(format!("内层调参 {algo}  外折 {excluded}  参数值 {value}"))?;
        let mut cfg = p.clone();
        if let Some(scalar) = value.as_f64() {
            legacy_choice(&mut cfg, algo, scalar)?;
        } else {
            search::configure(&mut cfg, algo, &value)?;
        }
        cfg.parameters.validate()?;
        let mut entry = json!({"value":value});
        match inner.evaluate(work, &cfg, algo, metric, &mut entry) {
            Ok(score) => {
                entry["score"] = json!(score);
                let utility = merit(metric, score);
                if utility > quality + 1e-12 {
                    best = Some((value, cfg));
                    quality = utility;
                }
            }
            Err(err) => {
                work.progress.check()?;
                entry["error"] = json!(err.to_string());
            }
        }
        candidates.push(entry);
    }
    let (chosen, config) = best.ok_or_else(|| {
        format!(
            "SDMFLOW_TUNING_FAILED: {algo} 内层候选模型全部失败，首个原因 {}",
            candidates
                .first()
                .and_then(|r| r["error"].as_str())
                .unwrap_or("没有候选")
        )
    })?;
    let mut record = json!({
        "holdout": excluded, "n_train": inner.rows.len(), "folds": inner.folds,
        "metric": metric, "chosen": chosen, "effective_settings": settings::snapshot(&config, algo)
    });
    if let Some(space) = p.search.get(algo) {
        let total = space.combinations();
        record["search"] = json!({
            "combinations":total, "budget":space.budget, "attempted":candidates.len(),
            "skipped":total-candidates.len(), "strategy": if total>space.budget {"sample_without_replacement"} else {"cartesian"},
            "seed":p.seed, "split_seed":inner.seed, "direction":direction(metric),
            "inner_strategy":inner.strategy,
            "failed": candidates.iter().filter(|c| c.get("error").is_some()).count(),
            "fit_budget": inner.folds*candidates.len(),
            "selection":"pooled_inner_predictions", "retained":"winner_refit_only"
        });
    }
    if let Some(detail) = inner.assignment {
        record["inner_assignment"] = detail;
        record["inner_strategy"] = json!(inner.strategy);
    }
    record["candidates"] = Value::Array(candidates);
    Ok((config, record))
}

fn legacy_choice(candidate: &mut Project, algo: &str, value: f64) -> Result<()> {
    if matches!(algo, "GBM" | "RF" | "RFd" | "XGBOOST" | "ANN" | "DNN") && value.fract() != 0. {
        return Err("候选数值需要整数".into());
    }
    match algo {
        "GAM" => candidate.parameters.smoothing = value,
        "MARS" => candidate.parameters.mars_penalty = value,
        "FDA" => candidate.parameters.fda_penalty = value,
        "MAXENT" => candidate.parameters.maxent_penalty = value,
        "MAXNET" => candidate.parameters.maxnet_penalty = value,
        "ANN" => candidate.parameters.ann_units = value as usize,
        "DNN" => {
            candidate.parameters.dnn_layers = vec![value as usize, ((value as usize) / 2).max(1)]
        }
        "GLM" => candidate.ridge = value,
        "SRE" => candidate.sre_quantile = value,
        "CTA" => candidate.tree.cta_cp = value,
        "GBM" => candidate.tree.gbm_depth = value as usize,
        "RF" | "RFd" if candidate.tree.rf_reference => {
            candidate.tree.rf_depth_limit = Some(value as usize);
            candidate.tree.depth = value as usize;
        }
        _ => candidate.tree.depth = value as usize,
    }

    Ok(())
}
