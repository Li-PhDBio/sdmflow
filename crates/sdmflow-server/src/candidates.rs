//! Read only sealed training metrics. Never refit, compare outer folds as if
//! they shared data, or replace the selected model during candidate review.
use crate::{
    App,
    error::{Fault, Result, blocking},
    workflow::RunFiles,
};
use axum::{
    Json,
    extract::{Path as Id, State},
};
use serde_json::{Value, json};
use std::path::Path;

fn invalid() -> Fault {
    Fault::model("SDMFLOW_CANDIDATES: 归档的候选参数或选择记录不一致")
}

fn parameters(algo: &str, value: &Value) -> Result<Value> {
    if value.is_object() {
        return Ok(value.clone());
    }
    if !value.is_number() {
        return Err(invalid());
    }
    let key = match algo {
        "GLM" => "ridge",
        "SRE" => "sre_quantile",
        "CTA" => "cta_cp",
        "GAM" => "smoothing",
        "MAXENT" => "maxent_penalty",
        "MAXNET" => "maxnet_penalty",
        "ANN" => "ann_units",
        "MARS" => "mars_penalty",
        "FDA" => "fda_penalty",
        "GBM" => "gbm_depth",
        "RF" | "RFd" | "XGBOOST" => "depth",
        "DNN" => {
            let width = value.as_f64().ok_or_else(invalid)? as u64;
            return Ok(json!({"dnn_layers":[width,(width/2).max(1)]}));
        }
        _ => return Err(invalid()),
    };
    Ok(json!({(key): value}))
}
fn utility(metric: &str, score: f64) -> f64 {
    match metric {
        "RMSE" | "MSE" | "MAE" | "Max_error" | "FAR" | "POFD" => -score,
        "BIAS" => -(score - 1.).abs(),
        _ => score,
    }
}
fn row(algo: &str, metric: &str, c: &Value, id: usize, selected: bool) -> Result<Value> {
    let score = &c["score"];
    let eligible = c["eligible"]
        .as_bool()
        .unwrap_or_else(|| score.is_number() && c["error"].is_null());
    if selected && !eligible {
        return Err(invalid());
    }
    let mut r = json!({"id":id,"selected":selected,"eligible":eligible,
        "parameters":parameters(algo,&c["value"])?,"reason":c["exclusion"],"weight":c["aic_weight"]});
    for key in [
        "auc",
        "auc_sd",
        "score",
        "or10",
        "or10_sd",
        "or_mtp",
        "or_mtp_sd",
        "ncoef",
        "aicc",
        "delta_aicc",
        "aic_weight",
        "rank",
        "exclusion",
        "converged",
        "feature_classes",
        "error",
        "aicc_status",
        "presence_n",
        "background_n",
        "negative_n",
        "failed_fold",
    ] {
        if let Some(v) = c.get(key) {
            r[key] = v.clone();
        }
    }
    if r["auc"].is_null() && metric == "AUCroc" {
        r["auc"] = score.clone()
    }
    Ok(r)
}
fn rank_ordinary(rows: &mut [Value], metric: &str, winner: usize) -> Result<()> {
    let mut scored = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if r["eligible"] == true {
            scored.push((i, utility(metric, r["score"].as_f64().ok_or_else(invalid)?)));
        }
    }
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    // Keep the archived winner first, including the learner's near-tie convention.
    let pos = scored
        .iter()
        .position(|&(i, _)| i + 1 == winner)
        .ok_or_else(invalid)?;
    if scored[0].1 - scored[pos].1 > 1e-12 {
        return Err(invalid());
    }
    scored[..=pos].rotate_right(1);
    for (rank, (i, _)) in scored.iter().enumerate() {
        rows[*i]["rank"] = json!(rank + 1)
    }
    Ok(())
}

fn maxent_inner(folder: &str, t: &Value) -> Result<Value> {
    let info = &t["selection"];
    let holdout = t["holdout"].as_u64().ok_or_else(invalid)?;
    let metric = t["metric"].as_str().ok_or_else(invalid)?;
    let winner = info["winner_id"].as_u64().ok_or_else(invalid)?;
    let candidates = t["candidates"].as_array().ok_or_else(invalid)?;
    let directory = format!("maxent_tuning/RUN{holdout}");
    if info["directory"] != directory
        || info["metric"] != metric
        || !(1..=candidates.len() as u64).contains(&winner)
    {
        return Err(invalid());
    }
    let mut rows = Vec::with_capacity(candidates.len());
    for (index, item) in candidates.iter().enumerate() {
        let selected = item["id"] == winner;
        let score = match metric {
            "auc.val.avg" => &item["auc_val"]["avg"],
            "auc.diff.avg" => &item["auc_diff"]["avg"],
            "or.mtp.avg" => &item["or_mtp"]["avg"],
            "or.10p.avg" => &item["or_10p"]["avg"],
            "AICc" => &item["aicc"],
            _ => return Err(invalid()),
        };
        let eligible = item["status"] == "ok" && item["error"].is_null() && score.is_number();
        if item["id"] != index + 1
            || !item["fc"].is_string()
            || !item["rm"].is_number()
            || (item["rank"] == 1) != selected
            || selected
                && (!eligible
                    || item["rm"] != t["chosen"]
                    || item["fc"] != t["chosen_fc"]
                    || item["rm"] != info["rm"]
                    || item["fc"] != info["fc"]
                    || score != &info["score"])
        {
            return Err(invalid());
        }
        rows.push(json!({"id":item["id"],"rank":item["rank"],"selected":selected,"eligible":eligible,
            "parameters":{"fc":item["fc"],"rm":item["rm"]},"score":score,"auc":item["auc_val"]["avg"],
            "auc_sd":item["auc_val"]["sd"],"or10":item["or_10p"]["avg"],"or10_sd":item["or_10p"]["sd"],
            "or_mtp":item["or_mtp"]["avg"],"or_mtp_sd":item["or_mtp"]["sd"],"ncoef":item["ncoef"],
            "aicc":item["aicc"],"delta_aicc":item["delta_aicc"],"aic_weight":item["weight"],
            "weight":item["weight"],"aicc_status":item["aicc_note"],"error":item["error"],
            "feature_classes":item["fc"],"reason":item["status"]}));
    }
    Ok(
        json!({"id":format!("{folder}MAXENT/RUN{holdout}"),"path":format!("{folder}{directory}/candidates.csv"),
      "kind":"maxent_inner","algorithm":"MAXENT","inner_algorithm":info["algorithm"],"holdout":holdout,
      "winner":winner,"metric":metric,"order":[metric],"rows":rows,"aicc_domain":info["aicc_domain"],
      "inner_folds":t["folds"],"n_train":t["n_train"],"direction":info["direction"],"scope":"this_training_partition_only"}),
    )
}

fn partition(algo: &str, folder: &str, path: &str, t: &Value) -> Result<Value> {
    if algo == "MAXENT" && t["selection"]["refit"] == "maxent.jar" {
        return maxent_inner(folder, t);
    }
    let holdout = t["holdout"].as_u64().ok_or_else(invalid)?;
    let metric = t["metric"].as_str().ok_or_else(invalid)?;
    let candidates = t["candidates"].as_array().ok_or_else(invalid)?;
    let policy = &t["selection"];
    let winner = if policy.is_object() {
        policy["winner_id"].as_u64().ok_or_else(invalid)? as usize
    } else {
        1 + candidates
            .iter()
            .position(|c| c["value"] == t["chosen"] && c["error"].is_null())
            .ok_or_else(invalid)?
    };
    if winner == 0
        || candidates
            .get(winner - 1)
            .is_none_or(|w| w["value"] != t["chosen"])
    {
        return Err(invalid());
    }
    let mut rows = Vec::with_capacity(candidates.len());
    for (i, c) in candidates.iter().enumerate() {
        let selected = i + 1 == winner;
        if policy.is_object()
            && (c["id"] != i + 1 || c["selected"] != selected || (selected && c["rank"] != 1))
        {
            return Err(invalid());
        }
        rows.push(row(algo, metric, c, i + 1, selected)?)
    }
    if !policy.is_object() {
        rank_ordinary(&mut rows, metric, winner)?;
    }
    let tag = if algo == "MAXNET" {
        format!("{folder}RUN{holdout}")
    } else {
        format!("{folder}{algo}/RUN{holdout}")
    };
    let source = policy["folder"]
        .as_str()
        .map(|v| format!("{folder}{v}/candidates.csv"))
        .unwrap_or_else(|| path.to_owned());
    let order = policy
        .get("order")
        .cloned()
        .unwrap_or_else(|| json!([metric]));
    Ok(
        json!({"id":tag,"path":source,"algorithm":algo,"holdout":holdout,"winner":winner,"metric":metric,
        "order":order,"rows":rows,"aicc_domain":policy["aicc_domain"],"max_or10":policy["max_or10"],
        "require_convergence":policy["require_convergence"],"n_train":t["n_train"],"inner_folds":t["folds"],
        "direction":t["search"]["direction"],"scope":"this_training_partition_only"}),
    )
}

pub(crate) fn catalog(root: &Path) -> Result<Value> {
    let files = RunFiles::open(root)?;
    let mut folds = vec![];
    let mut total = 0;
    let mut seen = std::collections::HashSet::new();
    for name in files.digests.keys() {
        let Some(prefix) = name.strip_suffix("metrics.json") else {
            continue;
        };
        if !prefix.is_empty()
            && (!prefix.ends_with('/')
                || !files.digests.contains_key(&format!("{prefix}samples.csv")))
        {
            continue;
        }
        let data = files.document(name)?;
        for (algo, model) in data.as_object().ok_or_else(invalid)? {
            let Some(rows) = model["tuning"].as_array() else {
                continue;
            };
            for item in rows {
                let group = partition(algo, prefix, name, item)?;
                if !seen.insert(group["id"].clone()) {
                    return Err(invalid());
                }
                total += group["rows"].as_array().ok_or_else(invalid)?.len();
                if total > 50_000 {
                    return Err(Fault::model("SDMFLOW_CANDIDATES_LIMIT: 请按批次导出核查"));
                }
                folds.push(group)
            }
        }
    }
    folds.sort_by_key(|x| {
        (
            x["algorithm"].as_str().unwrap_or_default().to_string(),
            x["holdout"].as_u64().unwrap_or(0),
        )
    });
    Ok(json!({"folds":folds,"count":total,"scope":"within_partition","schema":1}))
}
pub async fn list(State(s): State<App>, Id(id): Id<String>) -> Result<Json<Value>> {
    s.queue.completed(&id)?;
    let root = s.store.result(&id)?;
    let guard = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    blocking(move || {
        let _permit = guard;
        Ok(Json(catalog(&root)?))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maxent_inner_catalog_preserves_the_feature_classes_as_well_as_the_multiplier() {
        let mut t = json!({"holdout":3,"folds":4,"n_train":125,"metric":"auc.val.avg","chosen":1.,"chosen_fc":"LQ",
          "selection":{"refit":"maxent.jar","directory":"maxent_tuning/RUN3","winner_id":2,"score":0.78,
             "metric":"auc.val.avg","direction":"maximize","rm":1.,"fc":"LQ","aicc_domain":"background"},
          "candidates":[{"id":1,"fc":"L","rm":1.,"rank":2,"status":"ok","auc_val":{"avg":0.6,"sd":0.05}},
                        {"id":2,"fc":"LQ","rm":1.,"rank":1,"status":"ok","auc_val":{"avg":0.78,"sd":0.06}},
                        {"id":3,"fc":"LQH","rm":1.,"rank":null,"status":"failed","error":"bounded"}]});
        let got = partition("MAXENT", "PA1_RUN2/", "PA1_RUN2/metrics.json", &t).unwrap();
        assert_eq!(got["kind"], "maxent_inner");
        assert_eq!(got["path"], "PA1_RUN2/maxent_tuning/RUN3/candidates.csv");
        assert_eq!(got["rows"][1]["parameters"], json!({"fc":"LQ","rm":1.}));
        assert_eq!(got["rows"][1]["selected"], true);
        assert_eq!(got["rows"][1]["score"], 0.78);
        assert_eq!(got["rows"][2]["eligible"], false);
        t["chosen_fc"] = json!("L");
        assert!(partition("MAXENT", "", "metrics.json", &t).is_err());
    }
}
