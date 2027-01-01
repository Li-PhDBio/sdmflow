//! Training, parameter search and deterministic reduction of model results.
use super::*;

mod maxent_inner;
mod search;
mod tuning;
mod validation;
pub(super) use search::validate_search;
pub use search::Search;
pub use validation::{evaluate_folds, FoldEvaluation};

pub(super) fn chosen_settings(
    p: &Project,
    algo: &str,
    tuning: Option<&serde_json::Value>,
) -> Result<Option<Project>> {
    let Some(value) = tuning
        .and_then(|t| t.get("chosen"))
        .filter(|v| v.is_object())
    else {
        return Ok(None);
    };
    let mut out = p.clone();
    search::configure(&mut out, algo, value)?;
    Ok(Some(out))
}

struct Training<'a> {
    stage: &'a Path,
    external: &'a [Record],
    rows: &'a [Record],
    units: Option<Vec<usize>>,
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
    // Inner and outer fits must use the same weights, transforms and scoring backend.
    fn fit_one(
        &self,
        p: &Project,
        algo: &str,
        rows: &[Record],
        fold: usize,
        seed: u64,
    ) -> Result<Fitted> {
        self.progress.check()?;
        let mut data = train(p, self.features, rows, fold)?;
        let selection = screening::select(p, self.features, rows, fold)?;
        if let Some(kept) = &selection {
            kept.reduce(&mut data)?;
        }

        let fit = if algo == "MAXENT" {
            if p.weights == "user" {
                return Err("MAXENT 不支持用户指定样本权重".into());
            }
            let coords = rows
                .iter()
                .filter(|r| fold == 0 || r.fold != fold)
                .map(|r| (r.lon, r.lat))
                .collect::<Vec<_>>();
            crate::maxent_runner::train(
                &data,
                &coords,
                &self.cache.path,
                self.progress,
                &p.parameters,
            )?
        } else {
            sdmflow_engine::design::fit(
                algo,
                &data,
                &p.response,
                p.ridge,
                p.sre_quantile,
                &p.tree,
                seed,
                &p.formula,
                p.interactions,
                &p.categorical,
                &p.parameters,
            )?
        };
        let fit = p.postfit(algo, fit, &data)?;
        Ok(match selection {
            Some(selection) => Fitted::Selected {
                selection,
                fit: Box::new(fit),
            },
            None => fit,
        })
    }

    fn learn(&self, p: &Project, algo: &str, fold: usize) -> Result<archive::Fold> {
        // Candidate evidence needs all internal predictions and cannot be
        // reconstructed from the checkpoint that only stores the winning fit.
        if let ("MAXENT", Some(rule)) = (algo, &p.parameters.maxent_tuning) {
            return maxent_inner::choose(self, p, fold, rule);
        }
        if let Some(rule) = p.search.get(algo).and_then(|s| s.selection.as_ref()) {
            return tuning::choice::choose(self, p, fold, rule);
        }
        if let Some(record) = self.cache.read_fit(algo, fold) {
            if p.tune && self.units.is_some() {
                tuning::restore_assignment(self, p, algo, fold, record.tuning.as_ref())?;
            }
            let reused = if fold != 0 {
                &self.progress.reused
            } else {
                &self.progress.reused_full
            };
            reused.fetch_add(1, Ordering::Relaxed);
            return Ok(record);
        }
        let tuned = p
            .tune
            .then(|| tuning::calibrate(self, p, algo, fold))
            .transpose()?;
        let config = tuned.as_ref().map_or(p, |(chosen, _)| chosen);
        let seed = if algo == "CTA" || (matches!(algo, "RF" | "RFd") && p.tree.rf_reference) {
            p.seed
        } else {
            p.seed.wrapping_add(fold as u64)
        };
        let model = self.fit_one(config, algo, self.rows, fold, seed)?;
        let record = archive::Fold {
            model,
            tuning: tuned.map(|(_, log)| log),
        };
        self.progress.check()?;
        self.cache.store_fit(algo, fold, &record)?;
        Ok(record)
    }

    fn task(
        &self,
        p: &Project,
        algo: &str,
        id: usize,
        fold: usize,
        design: &spatial_cv::Design,
    ) -> Result<Finished> {
        if fold == 0 || !design.buffered() {
            return self.fit_task(p, algo, id, fold);
        }
        // Materialize one subset per worker so tuning, calibration, scoring and
        // archives receive the same rows. Do not relabel the validation fold.
        let original: Vec<_> = (0..self.rows.len())
            .filter(|&i| !design.omitted(i, fold))
            .collect();
        if original.len() == self.rows.len() {
            return self.fit_task(p, algo, id, fold);
        }
        self.progress.check()?;
        let rows: Vec<_> = original.iter().map(|&i| self.rows[i].clone()).collect();
        let units = self
            .units
            .as_ref()
            .map(|v| original.iter().map(|&i| v[i]).collect());
        let work = Training {
            rows: &rows,
            units,
            ..*self
        };
        let mut finished = work.fit_task(p, algo, id, fold)?;
        let Payload::Held(values) = &mut finished.payload else {
            return Err("SDMFLOW_CV_BUFFER_ALIGNMENT".into());
        };
        for (index, _) in values {
            *index = original[*index];
        }
        Ok(finished)
    }

    fn fit_task(&self, p: &Project, algo: &str, id: usize, fold: usize) -> Result<Finished> {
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
        let importance = statistics::permutation(
            p,
            algo,
            self.features,
            &checkpoint.model,
            self.rows,
            &values,
            self.progress,
        )?;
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
    design: &spatial_cv::Design,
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
        units: spatial_cv::tuning_units(p, rows)?,
        stage,
        external,
        rows,
        features,
        classes,
        progress,
        cache,
    };
    let mut jobs = execution::ordered(p, &mut execution, k, progress, |id, fold| {
        work.task(&planned[id], &p.models[id], id, fold, design)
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
        if let Some(info) = details.get("glm_selection") {
            report[algo]["glm_selection"] = info.clone();
        }
        if let Some(info) = details.get("nnet") {
            report[algo]["nnet"] = info.clone();
        }
        if let Some(selection) = details.get("variable_selection") {
            report[algo]["variable_selection"] = selection.clone();
        }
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
