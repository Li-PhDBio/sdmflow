//! Training, parameter search and deterministic reduction of model results.
use super::*;

struct Training<'a> {
    stage: &'a Path,
    external: &'a [Record],
    rows: &'a [Record],
    features: &'a [String],
    classes: usize,
    progress: &'a Progress,
    cache: &'a Cache,
}

enum Payload {
    Held(Vec<(usize, f64)>),
    Full(Box<Fitted>, Vec<f64>),
}

struct Finished {
    importance: Vec<Option<f64>>,
    member: archive::Member,
    details: serde_json::Value,
    threshold: f64,
    choice: Option<serde_json::Value>,
    payload: Payload,
}

impl Training<'_> {
    fn learn(&self, p: &Project, algo: &str, fold: usize) -> Result<archive::Fold> {
        let (progress, cache, features, rows) =
            (self.progress, self.cache, self.features, self.rows);
        if let Some(record) = cache.read_fit(algo, fold) {
            if fold != 0 {
                progress.reused.fetch_add(1, Ordering::Relaxed);
            } else {
                progress.reused_full.fetch_add(1, Ordering::Relaxed);
            }
            return Ok(record);
        }
        let mut tuning_record = None;
        let chosen;
        let p = if p.tune {
            let (params, record) = calibrate(p, algo, features, rows, fold, progress, cache)?;
            chosen = params;
            tuning_record = Some(record);
            &chosen
        } else {
            p
        };
        let data = train(p, features, rows, fold)?;
        let model: Result<Fitted> = if algo == "MAXENT" {
            if p.weights == "user" {
                return Err("MAXENT 不支持用户指定样本权重".into());
            }
            let coords = rows
                .iter()
                .filter(|r| fold == 0 || r.fold != fold)
                .map(|r| (r.lon, r.lat))
                .collect::<Vec<_>>();
            crate::maxent_runner::train(&data, &coords, &cache.path, progress, &p.parameters)
        } else {
            Ok(sdmflow_engine::design::fit(
                algo,
                &data,
                &p.response,
                p.ridge,
                p.sre_quantile,
                &p.tree,
                if algo == "CTA" || (matches!(algo, "RF" | "RFd") && p.tree.rf_reference) {
                    p.seed
                } else {
                    p.seed.wrapping_add(fold as u64)
                },
                &p.formula,
                p.interactions,
                &p.categorical,
                &p.parameters,
            )?)
        };
        let record = archive::Fold {
            model: p.postfit(algo, model?, &data)?,
            tuning: tuning_record,
        };
        progress.check()?;
        cache.store_fit(algo, fold, &record)?;
        Ok(record)
    }

    fn task(&self, p: &Project, algo: &str, id: usize, fold: usize) -> Result<Finished> {
        let checkpoint = self.learn(p, algo, fold)?;
        self.progress.check()?;
        let values = self
            .rows
            .iter()
            .map(|row| checkpoint.model.predict(&row.x))
            .collect::<Vec<_>>();
        self.progress.check()?;
        let (member, details, threshold) = archive::retain(
            p,
            self.stage,
            algo,
            fold,
            if fold == 0 { id } else { 0 },
            self.features,
            self.classes,
            self.rows,
            self.external,
            &checkpoint.model,
            &values,
            checkpoint.tuning.as_ref(),
        )?;
        let importance =
            statistics::permutation(p, &checkpoint.model, self.rows, &values, self.progress)?;
        // Fold models live on disk; only retain their held-out predictions.
        let payload = if fold == 0 {
            Payload::Full(Box::new(checkpoint.model), values)
        } else {
            Payload::Held(
                values
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| self.rows[*i].fold == fold)
                    .collect(),
            )
        };
        Ok(Finished {
            importance,
            member,
            details,
            threshold,
            choice: checkpoint.tuning,
            payload,
        })
    }
}
fn train(p: &Project, names: &[String], rows: &[Record], holdout: usize) -> Result<TrainingData> {
    let part = rows
        .iter()
        .filter(|r| holdout == 0 || r.fold != holdout)
        .collect::<Vec<_>>();
    let n = part.len() as f64;
    let positives = part.iter().map(|r| r.y).sum::<f64>();
    let class_weights = p
        .prevalence
        .map(|v| {
            sdmflow_engine::calibration::prevalence_weights(
                positives as usize,
                (n - positives) as usize,
                v,
            )
        })
        .transpose()?;
    Ok(TrainingData {
        features: part.iter().map(|r| r.x.clone()).collect(),
        labels: part.iter().map(|r| r.y).collect(),
        weights: Some(
            part.iter()
                .map(|r| {
                    if let Some((yes, no)) = class_weights {
                        if r.y == 1. {
                            yes
                        } else {
                            no
                        }
                    } else if p.weights == "balanced" {
                        0.5 * n / if r.y == 1. { positives } else { n - positives }
                    } else {
                        r.weight
                    }
                })
                .collect(),
        ),
        variable_names: names.to_vec(),
        fold_ids: None,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build(
    stage: &Path,
    external: &[Record],
    p: &Project,
    rows: &[Record],
    features: &[String],
    k: usize,
    progress: &Progress,
    cache: &Cache,
) -> Result<Trained> {
    let ys = rows.iter().map(|r| r.y).collect::<Vec<_>>();
    let classes = if p.factor() {
        ys.iter().copied().fold(0., f64::max) as usize + 1
    } else {
        2
    };
    let planned = p
        .models
        .iter()
        .map(|algo| p.options_for(algo))
        .collect::<Vec<_>>();
    let mut execution = execution::Plan::for_job(p, rows.len(), features.len(), k);
    let work = Training {
        stage,
        external,
        rows,
        features,
        classes,
        progress,
        cache,
    };
    let mut jobs = execution::ordered(p, &mut execution, k, progress, |id, fold| {
        work.task(&planned[id], &p.models[id], id, fold)
    })?
    .into_iter();
    let mut members = Vec::new();
    let mut importances = Vec::new();
    let mut report = serde_json::Map::new();
    let mut cutoffs = vec![];
    let mut oof_cuts: Vec<Vec<f64>> = vec![];
    let mut oof = vec![];
    let mut full = vec![];
    let (mut fits, mut weights, mut selected) = (vec![], vec![], vec![]);
    for (id, algo) in p.models.iter().enumerate() {
        let p = &planned[id];
        let mut tuning = Vec::new();
        let mut held = vec![f64::NAN; rows.len()];
        let mut validation = vec![];
        let mut held_cuts = vec![p.cutoff; rows.len()];
        for fold in 1..=k {
            let item = jobs.next().ok_or("SDMFLOW_JOB_MISSING")?;
            let Payload::Held(values) = item.payload else {
                return Err("SDMFLOW_JOB_ORDER".into());
            };
            for (i, y) in values {
                if rows[i].fold != fold {
                    return Err("SDMFLOW_JOB_ORDER".into());
                }
                held_cuts[i] = item.threshold;
                held[i] = y;
            }
            if let Some(choice) = item.choice {
                tuning.push(choice);
            }
            importances.push(item.importance);
            members.push(item.member);
            validation.push(item.details);
        }
        let test_y = rows
            .iter()
            .filter(|r| r.fold > 0)
            .map(|r| r.y)
            .collect::<Vec<_>>();
        let test_scores = held
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .collect::<Vec<_>>();
        let pooled = p.measure(&test_y, &test_scores, classes)?;
        let measure = pooled["raw"][p.keys().0].as_f64().ok_or("评估分数无效")?;
        let auc = if p.binary() || p.factor() {
            measure
        } else {
            1. / (measure + 1e-12)
        };
        if p.min_auc.is_none_or(|threshold| auc >= threshold) {
            selected.push(id);
            weights.push(auc)
        }
        let item = jobs.next().ok_or("SDMFLOW_JOB_MISSING")?;
        let Payload::Full(fit, pred) = item.payload else {
            return Err("SDMFLOW_JOB_ORDER".into());
        };
        let fit = *fit;
        let details = item.details;
        if let Some(choice) = item.choice {
            tuning.push(choice);
        }
        importances.push(item.importance);
        members.push(item.member);
        cutoffs.push(item.threshold);
        oof_cuts.push(held_cuts);
        let calibration = &details["calibration"];
        report.insert(
            algo.clone(),
            json!({"class_weights":details["class_weights"],"base_settings":settings::snapshot(p,algo),"effective_settings":details["effective_settings"],"dnn_training":details["dnn_training"],"forest":details["forest"],"gbm_selection":details["gbm_selection"],"scaling":details["scaling"],"tuning":tuning,"folds":validation,"out_of_fold":pooled,"calibration":calibration,"evaluation":details["evaluation"],"selection":details["selection"],"training_optima":details["training_optima"]}),
        );
        if let Some(status) = details.get("convergence") {
            report.get_mut(algo).unwrap()["convergence"] = status.clone();
        }
        fits.push(fit);
        oof.push(held);
        full.push(pred);
    }
    if selected.is_empty() {
        return Err("SDMFLOW_NO_SELECTED_MODELS".into());
    }
    if weights.iter().sum::<f64>() == 0. {
        if p.ensemble == "EMwmean" {
            return Err("SDMFLOW_ZERO_ENSEMBLE_WEIGHT".into());
        }
        weights.fill(1.);
    }

    let mut ensemble_oof = vec![];
    for i in 0..rows.len() {
        if rows[i].fold == 0 {
            ensemble_oof.push(f64::NAN);
            continue;
        }
        let vals = selected.iter().map(|&j| oof[j][i]).collect::<Vec<_>>();
        let cuts = selected.iter().map(|&j| oof_cuts[j][i]).collect::<Vec<_>>();
        ensemble_oof.push(p.aggregate(&vals, &weights, &cuts)?);
    }
    let test_y = rows
        .iter()
        .filter(|r| r.fold > 0)
        .map(|r| r.y)
        .collect::<Vec<_>>();
    let tested = ensemble_oof
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .collect::<Vec<_>>();
    let scores = p.measure(&test_y, &tested, classes)?;
    let metrics: evaluation::Measures = serde_json::from_value(scores["raw"].clone())?;
    report.insert("ensemble".into(),json!({"method":p.ensemble,"descriptive_pooled_scores":scores,"selection_uses_oof":p.min_auc.is_some()||p.ensemble=="EMwmean","included":selected.iter().map(|&i|p.models[i].as_str()).collect::<Vec<_>>()}));
    oof.push(ensemble_oof);
    let ranges = (0..features.len())
        .map(|j| {
            rows.iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), r| {
                    (a.min(r.x[j]), b.max(r.x[j]))
                })
        })
        .collect();
    Ok(Trained {
        importances,
        execution,
        members,
        bundle: Bundle {
            classes: if p.factor() { classes } else { 0 },
            version: 1,
            variables: features.to_vec(),
            names: p.models.clone(),
            fits,
            selected,
            reference: None,
            comparison: None,
            cutoffs,
            weights,
            ranges,
        },
        report: serde_json::Value::Object(report),
        oof,
        full,
        metrics,
    })
}

fn calibrate(
    p: &Project,
    algo: &str,
    features: &[String],
    rows: &[Record],
    excluded: usize,
    progress: &Progress,
    cache: &Cache,
) -> Result<(Project, serde_json::Value)> {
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
    let values = p.grid.get(algo).cloned().unwrap_or(defaults);
    let mut inner = rows
        .iter()
        .filter(|r| excluded == 0 || r.fold != excluded)
        .cloned()
        .collect::<Vec<_>>();
    let mut cfg = p.clone();
    let groups = if p.factor() || p.binary() {
        1 + inner.iter().map(|r| r.y as usize).max().unwrap_or(0)
    } else {
        1
    };
    let smallest = (0..groups)
        .map(|i| {
            inner
                .iter()
                .filter(|r| groups == 1 || r.y as usize == i)
                .count()
        })
        .min()
        .unwrap_or(0);
    if smallest < 2 {
        return Err("无法在训练折内形成至少两组样本，请关闭调参或补充数据".into());
    }
    cfg.folds = 3.min(smallest);
    cfg.cv = "kfold".into();
    cfg.seed = p.seed.wrapping_add(31 * excluded as u64).max(1);
    let k = folds(&cfg, features, &mut inner)?;
    let mut candidates = Vec::new();
    let mut best = None;
    let mut quality = f64::NEG_INFINITY;
    for value in values {
        progress.step(format!("内层调参 {algo}  外折 {excluded}  参数值 {value}"))?;
        let mut candidate = cfg.clone();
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
                candidate.parameters.dnn_layers =
                    vec![value as usize, ((value as usize) / 2).max(1)]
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
        candidate.parameters.validate()?;
        let mut held = vec![0.; inner.len()];
        let mut failure = None;
        let mut stops = Vec::new();
        for fold in 1..=k {
            progress.check()?;
            let training = train(&candidate, features, &inner, fold)?;
            let model = if algo == "MAXENT" {
                let xy = inner
                    .iter()
                    .filter(|r| r.fold != fold)
                    .map(|r| (r.lon, r.lat))
                    .collect::<Vec<_>>();
                crate::maxent_runner::train(
                    &training,
                    &xy,
                    &cache.path,
                    progress,
                    &candidate.parameters,
                )
                .map_err(|e| e.to_string())
            } else {
                sdmflow_engine::design::fit(
                    algo,
                    &training,
                    &candidate.response,
                    candidate.ridge,
                    candidate.sre_quantile,
                    &candidate.tree,
                    if matches!(algo, "RF" | "RFd") && candidate.tree.rf_reference {
                        cfg.seed
                    } else {
                        cfg.seed.wrapping_add(fold as u64)
                    },
                    &candidate.formula,
                    candidate.interactions,
                    &candidate.categorical,
                    &candidate.parameters,
                )
            };
            match model.and_then(|fit| candidate.postfit(algo, fit, &training)) {
                Ok(model) => {
                    if let Some(stat) = convergence::diagnostic(&model) {
                        stops.push(json!({"fold":fold,"status":stat}));
                    }
                    for (i, r) in inner.iter().enumerate().filter(|(_, r)| r.fold == fold) {
                        held[i] = model.predict(&r.x);
                    }
                }
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            }
        }
        if let Some(error) = failure {
            candidates.push(json!({"value":value,"error":error}));
            continue;
        }
        let actual = inner.iter().map(|v| v.y).collect::<Vec<_>>();
        let key = p.tuning_metric.as_deref().unwrap_or(p.keys().0);
        let Some(score) = p.measure(&actual, &held, groups)?["raw"][key].as_f64() else {
            candidates.push(
                json!({"value":value,"error":format!("SDMFLOW_TUNING_UNDEFINED: {key} 无法计算")}),
            );
            continue;
        };
        let mut candidate_score = json!({"value":value,"score":score});
        if !stops.is_empty() {
            candidate_score["convergence"] = json!(stops);
        }
        candidates.push(candidate_score);
        let utility = match key {
            "RMSE" | "MSE" | "MAE" | "Max_error" | "FAR" | "POFD" => -score,
            "BIAS" => -(score - 1.).abs(),
            _ => score,
        };
        if utility > quality + 1e-12 {
            best = Some((value, candidate));
            quality = utility;
        }
    }
    let (chosen, mut config) = best.ok_or("内层候选模型全部失败")?;
    config.seed = p.seed;
    let applied = settings::snapshot(&config, algo);
    Ok((
        config,
        json!({"holdout":excluded,"n_train":inner.len(),"folds":k,"metric":p.tuning_metric.as_deref().unwrap_or(p.keys().0),"candidates":candidates,"chosen":chosen,"effective_settings":applied}),
    ))
}
