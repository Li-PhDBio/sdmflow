//! Opt-in, within-training MAXNET comparison. Each outer fold has a private
//! audit directory. No external or outer validation score participates.
use super::*;
use sdmflow_engine::model_choice::{
    fold_statistics, information_criterion, Policy, Summary as Scores,
};

mod audit;
use audit::Audit;

const ALGO: &str = "MAXNET";

struct Comparison<'a, 'b> {
    work: &'a Training<'b>,
    inner: &'a Inner,
    rule: &'a Policy,
    seed: u64,
}

fn average(values: &[f64]) -> (f64, f64) {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let sd =
        (values.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (values.len() - 1) as f64).sqrt();
    (mean, sd)
}

fn metadata(model: &Fitted) -> Result<Value> {
    let mut detail = convergence::diagnostic(model).ok_or("SDMFLOW_CHOICE_BACKEND")?;
    if let Fitted::Selected { selection, .. } = model {
        detail["selected_indices"] = json!(selection.indices);
    }
    Ok(detail)
}

impl Comparison<'_, '_> {
    fn trial(
        &self,
        id: usize,
        cfg: &Project,
        audit: &mut Audit,
        entry: &mut Value,
    ) -> Result<(Scores, Fitted)> {
        let mut auc = Vec::new();
        let mut or10 = Vec::new();
        let mut or_mtp = Vec::new();
        let mut converged = true;
        let mut folds = Vec::new();
        let mut stops = Vec::new();
        for fold in 1..=self.inner.folds {
            entry["failed_fold"] = json!(fold);
            let seed = self.inner.seed.wrapping_add(fold as u64);
            let model = self.work.fit_one(cfg, ALGO, &self.inner.rows, fold, seed)?;
            let detail = metadata(&model)?;
            converged &= detail["converged"] == true;
            let scores = audit.score(self.work, self.inner, id, fold, &model, &entry["value"])?;
            let stats = fold_statistics(&scores.training_presence, &scores.labels, &scores.scores)?;
            auc.push(stats.auc);
            or10.push(stats.or10);
            or_mtp.push(stats.or_mtp);
            let mut data = serde_json::to_value(stats)?;
            data["fold"] = json!(fold);
            data["seed"] = json!(seed);
            data["training"] = json!(self.inner.rows.len() - scores.labels.len());
            data["validation"] = json!(scores.labels.len());
            data["score"] = json!(stats.auc);
            folds.push(data);
            stops.push(json!({"fold":fold,"status":detail}));
        }
        entry["inner"] = Value::Array(folds);
        entry["convergence"] = Value::Array(stops);
        let average_score = |values: &[f64], row: &mut Value, key: &str| {
            let (mean, sd) = average(values);
            row[key] = json!(mean);
            row[format!("{key}_sd")] = json!(sd);
            mean
        };
        let auc = average_score(&auc, entry, "auc");
        let or10 = average_score(&or10, entry, "or10");
        let or_mtp = average_score(&or_mtp, entry, "or_mtp");
        entry["score"] = json!(auc);

        // All rows here are the outer training subset. RUN0 is never scheduled
        // in fold-only mode, and this refit is reused if the candidate wins.
        entry["failed_fold"] = json!(0);
        let fitted = self
            .work
            .fit_one(cfg, ALGO, &self.inner.rows, 0, self.seed)?;
        let detail = metadata(&fitted)?;
        let ncoef = fitted.maxnet_ncoef()?;
        let refit = audit.score(self.work, self.inner, id, 0, &fitted, &entry["value"])?;
        entry["ncoef"] = json!(ncoef);
        entry["feature_classes"] = detail["feature_classes"].clone();
        let fit_converged = detail["converged"] == true;
        converged &= fit_converged;
        entry["converged"] = json!(converged);
        entry["refit"] = detail;
        entry["failed_fold"] = Value::Null;
        let aicc = if self.rule.aicc_domain.is_none() {
            entry["aicc_status"] = json!("not_requested");
            None
        } else if !fit_converged {
            entry["aicc_status"] = json!("refit_not_converged");
            None
        } else {
            information(&refit, ncoef, entry)
        };
        Ok((
            Scores {
                auc,
                or10,
                or_mtp,
                ncoef,
                aicc,
                converged,
            },
            fitted,
        ))
    }
}

fn information(values: &audit::Values, ncoef: usize, entry: &mut Value) -> Option<f64> {
    match information_criterion(&values.log_presence, &values.log_background, ncoef) {
        Ok(info) => {
            entry["log_normalizer"] = json!(info.log_normalizer);
            entry["log_likelihood"] = json!(info.log_likelihood);
            entry["aic"] = json!(info.aic);
            entry["aicc"] = json!(info.aicc);
            entry["aicc_status"] = json!("ok");
            Some(info.aicc)
        }
        Err(reason) => {
            entry["aicc_status"] = json!(reason);
            None
        }
    }
}

// Only compare candidates with finite AICc on this exact training domain.
fn relative_information(candidates: &mut [Value]) -> usize {
    let Some(best) = candidates
        .iter()
        .filter_map(|v| v["aicc"].as_f64())
        .reduce(f64::min)
    else {
        return 0;
    };
    let mut count = 0;
    let mut sum = 0.;
    for row in &mut *candidates {
        if let Some(value) = row["aicc"].as_f64() {
            let delta = value - best;
            row["delta_aicc"] = json!(delta);
            sum += (-0.5 * delta).exp();
            count += 1;
        }
    }
    for row in candidates {
        if let Some(delta) = row["delta_aicc"].as_f64() {
            row["aic_weight"] = json!((-0.5 * delta).exp() / sum);
        }
    }
    count
}

fn fail_if_io(error: &(dyn std::error::Error + 'static)) -> bool {
    error.is::<std::io::Error>() || error.is::<csv::Error>() || error.is::<serde_json::Error>()
}

pub(in crate::project::training) fn choose(
    work: &Training<'_>,
    p: &Project,
    excluded: usize,
    rule: &Policy,
) -> Result<archive::Fold> {
    let inner = split(work, p, ALGO, excluded)?;
    let values = choices(p, ALGO)?;
    let space = &p.search[ALGO];
    let estimated_rows = (inner.folds + 1)
        .saturating_mul(values.len())
        .saturating_mul(inner.rows.len());
    if estimated_rows.saturating_mul(128) > 128 * 1024usize.pow(3) {
        return Err(
            "SDMFLOW_CHOICE_SIZE: 候选审计表预计超过 128 GiB，请减少搜索预算或内折数".into(),
        );
    }
    let mut audit = Audit::new(work, &inner, excluded, rule)?;
    let task = Comparison {
        work,
        inner: &inner,
        rule,
        seed: p.seed.wrapping_add(excluded as u64),
    };
    let presence_n = inner.labels.iter().filter(|&&v| v == 1.).count();
    let mut candidates = Vec::with_capacity(values.len());
    let mut valid: Vec<(usize, Scores)> = Vec::new();
    let mut best: Option<(Scores, Fitted, Project)> = None;
    for (i, value) in values.into_iter().enumerate() {
        let id = i + 1;
        work.progress
            .step(format!("MAXNET 候选评估  外折 {excluded}  候选 {id}"))?;
        let mut cfg = p.clone();
        search::configure(&mut cfg, ALGO, &value)?;
        let mut item = json!({"id":id,"value":value,"eligible":false,"selected":false,
            "presence_n":presence_n,"negative_n":inner.rows.len()-presence_n,
            "background_n":(p.response=="presence").then_some(inner.rows.len()-presence_n)});
        match task.trial(id, &cfg, &mut audit, &mut item) {
            Ok((metrics, fit)) => {
                if let Some(reason) = rule.exclusion(&metrics) {
                    item["exclusion"] = json!(reason);
                } else {
                    item["eligible"] = json!(true);
                    valid.push((i, metrics));
                    if best
                        .as_ref()
                        .is_none_or(|(prior, _, _)| rule.compare(&metrics, prior).is_lt())
                    {
                        best = Some((metrics, fit, cfg));
                    }
                }
            }
            Err(error) => {
                work.progress.check()?;
                if fail_if_io(error.as_ref()) {
                    return Err(error);
                }
                item["error"] = json!(error.to_string());
                item["exclusion"] = json!("fit_failed");
            }
        }
        candidates.push(item);
    }
    let aicc_count = relative_information(&mut candidates);
    valid.sort_by(|a, b| rule.compare(&a.1, &b.1));
    let Some((_, model, config)) = best else {
        let first = &candidates[0];
        let cause = first["error"]
            .as_str()
            .or_else(|| {
                first["aicc_status"]
                    .as_str()
                    .filter(|_| first["exclusion"] == "aicc_unavailable")
            })
            .or_else(|| first["exclusion"].as_str())
            .unwrap_or("unavailable");
        return Err(format!("SDMFLOW_CHOICE_EMPTY: MAXNET 外折 {excluded} 的 {} 个候选均不合格，首个原因 {cause}，AICc 有效候选 {aicc_count}",candidates.len()).into());
    };
    for (rank, (i, _)) in valid.iter().enumerate() {
        candidates[*i]["rank"] = json!(rank + 1);
    }
    let winner = valid[0].0;
    candidates[winner]["selected"] = json!(true);
    let mut selection = serde_json::to_value(rule)?;
    selection["folder"] = json!(audit.folder);
    selection["winner_id"] = json!(winner + 1);
    selection["eligible"] = json!(valid.len());
    selection["aicc_candidates"] = json!(aicc_count);
    selection["aic_weight_basis"] = json!("all_finite_aicc_in_this_outer_training_partition");
    selection["thresholds"] =
        json!("training presences only, type 7 P10 and minimum, omission if strictly below");
    selection["validation"] =
        json!("fold means on withheld inner rows, used for selection, not independent test");
    selection["negative_role"] = json!(if p.response == "presence" {
        "background"
    } else {
        "observed_absence"
    });
    selection["density"] = if rule.aicc_domain.is_some() {
        json!("exp(log_raw) normalized on declared equal-weight calibration background rows; not a full raster")
    } else {
        Value::Null
    };
    selection["notes"] = json!(
        "内折均值用于选模，不能作为独立最终检验。仅在同一外层训练样本与同一声明背景域内比较 AICc。"
    );
    selection["score_scope"] = json!("unweighted_mean_inner_auc");
    selection["files"] = json!([
        "candidates.csv",
        "inputs.csv",
        "predictions.csv",
        "coefficients.csv"
    ]);
    selection["complexity"] = json!("exact nonzero beta count, excluding offset");
    selection["ties"] = json!("first_in_search_order");
    selection["scope"] = json!("outer_training_only");
    selection["cache"] = json!("recompute_for_audit");
    selection["holdout"] = json!(excluded);
    selection["refit_seed"] = json!(task.seed);
    selection["inner_folds"] = json!(inner.folds);
    selection["split_seed"] = json!(inner.seed);
    selection["planned_prediction_rows"] = json!(estimated_rows);
    audit.finish(&candidates, &selection)?;
    let attempts = candidates.len();
    let mut record = json!({
        "holdout":excluded,"n_train":inner.rows.len(),"folds":inner.folds,
        "metric":"AUCroc","selection":selection,"chosen":candidates[winner]["value"],
        "effective_settings":settings::snapshot(&config,ALGO),
        "search":{"combinations":space.combinations(),"budget":space.budget,"attempted":attempts,
            "skipped":space.combinations()-attempts,"seed":p.seed,"split_seed":inner.seed,
            "inner_strategy":inner.strategy,"selection":"lexicographic","order":rule.order,
            "failed":candidates.iter().filter(|c| c.get("error").is_some()).count(),
            "fit_budget":(inner.folds+1)*attempts,
            "retained":if rule.retain_candidates{"all_trial_models"}else{"winner_refit_only"}}
    });
    if let Some(detail) = inner.assignment {
        record["inner_assignment"] = detail;
    }
    record["candidates"] = Value::Array(candidates);
    work.progress.check()?;
    Ok(archive::Fold {
        model,
        tuning: Some(record),
    })
}
