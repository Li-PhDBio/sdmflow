use super::*;

// Snapshot the actual training configuration before it leaves the learner.
// The snapshot travels with the winning candidate, including cache replays.
pub(super) fn snapshot(p: &Project, algo: &str) -> serde_json::Value {
    let strategy = if algo == "GLM" && p.parameters.glm_tuning.is_some() {
        "glm_formula_selection"
    } else if algo == "DNN" && p.dnn_recipe != "inherit" {
        p.dnn_recipe.as_str()
    } else if p.uses_bigboss(algo) {
        "bigboss"
    } else if p.reference_options {
        "reference"
    } else {
        "manual"
    };
    let mut snapshot = json!({"strategy":strategy,"sre_quantile":p.sre_quantile,"tree":p.tree,"formula":p.formula,
        "interactions":p.interactions,"ridge":p.ridge,"parameters":p.parameters,"prevalence":p.prevalence});
    if algo == "ANN" {
        snapshot["parameters"]["ann_optimizer"] = json!(p.parameters.ann_optimizer);
        if p.parameters.ann_optimizer == "nnet" {
            snapshot["parameters"]["epochs"] = json!(p.parameters.epochs.unwrap_or(100));
            snapshot["inactive_parameters"] = json!(["learning_rate", "batch"]);
        }
    }
    if algo == "MAXNET" {
        snapshot["parameters"]["maxnet_solver"] = json!(p.parameters.maxnet_solver);
        if p.parameters.maxnet_solver == "glmnet" {
            snapshot["inactive_parameters"] = json!(["maxnet_iterations", "maxnet_restart"]);
            snapshot["path_levels"] = json!(200);
            snapshot["coordinate_pass_limit"] = json!(100000);
        }
        snapshot["parameters"]["maxnet_features"] = json!(p.parameters.maxnet_features);
        snapshot["parameters"]["maxnet_iterations"] = json!(p.parameters.maxnet_iterations);
        snapshot["parameters"]["maxnet_restart"] = json!(p.parameters.maxnet_restart);
    }
    snapshot
}

fn field(algo: &str, settings: &serde_json::Value) -> (&'static str, &'static str) {
    match algo {
        "GLM" => ("岭惩罚 ridge", "/ridge"),
        "SRE" => ("分位数", "/sre_quantile"),
        "CTA" => ("复杂度代价", "/tree/cta_cp"),
        "GBM" => ("分裂次数上限", "/tree/gbm_depth"),
        "RF" | "RFd" if settings["tree"]["rf_reference"] == true => {
            ("树深上限", "/tree/rf_depth_limit")
        }
        "ANN" => ("隐层单元", "/parameters/ann_units"),
        "DNN" => ("各隐层单元", "/parameters/dnn_layers"),
        "GAM" => ("平滑惩罚", "/parameters/smoothing"),
        "MARS" => ("剪枝惩罚", "/parameters/mars_penalty"),
        "FDA" => ("剪枝惩罚", "/parameters/fda_penalty"),
        "MAXENT" => ("正则乘数", "/parameters/maxent_penalty"),
        "MAXNET" => ("正则乘数", "/parameters/maxnet_penalty"),
        _ => ("树深上限", "/tree/depth"),
    }
}

pub(super) fn tuning_table(fit: &Trained, html: bool) -> String {
    let mut body = String::new();
    for algo in &fit.bundle.names {
        let model = &fit.report[algo];
        if algo == "DNN" {
            let recipe = model["effective_settings"]["strategy"]
                .as_str()
                .unwrap_or("manual");
            let fixed = matches!(recipe, "cito_default" | "cito_lower" | "cito_matched");
            let mut table = String::new();
            for (i, row) in std::iter::once(model)
                .chain(model["folds"].as_array().into_iter().flatten())
                .enumerate()
            {
                let name = if i == 0 {
                    "全数据".to_owned()
                } else {
                    format!("第 {i} 折")
                };
                let info = &row["dnn_training"];
                let layers = &row["effective_settings"]["parameters"]["dnn_layers"];
                let value = format!(
                    "{} · {} · {} · 学习率 {} · 批大小 {} · {} 轮 · 种子 {}",
                    layers,
                    info["activation"].as_str().unwrap_or(""),
                    info["optimizer"].as_str().unwrap_or(""),
                    info["learning_rate"],
                    info["batch_size"],
                    info["epochs"],
                    info["seed"]
                );
                let label = if fixed {
                    "固定结构，跳过宽度搜索"
                } else {
                    "训练参数"
                };
                let strategy = figures::esc(recipe);
                if html {
                    table.push_str(&format!("<tr><td>DNN</td><td>{name}</td><td>{label}</td><td>{strategy}</td><td>{value}</td></tr>"));
                } else {
                    table.push_str(&format!(
                        "| DNN | {name} | {label} | {strategy} | {value} |\n"
                    ));
                }
            }
            body.push_str(&table);
        }
        let Some(records) = model["tuning"].as_array() else {
            continue;
        };
        if records.is_empty() {
            continue;
        }
        let base = &model["base_settings"];
        let (label, key) = field(algo, base);
        let render = |cfg: &serde_json::Value| match cfg.pointer(key) {
            Some(serde_json::Value::Null) => "无限制".to_string(),
            Some(value) => figures::esc(&value.to_string()),
            None => "未记录".to_string(),
        };
        for entry in records.iter().rev() {
            let Some(fold) = entry["holdout"].as_u64() else {
                continue;
            };
            let run = if fold == 0 {
                "全数据".to_owned()
            } else {
                format!("第 {fold} 折")
            };
            let row = if fold == 0 {
                model
            } else {
                &model["folds"][fold as usize - 1]
            };
            if entry["chosen"].is_object() {
                body.push_str(&search_rows(
                    algo,
                    &run,
                    entry,
                    base,
                    &row["effective_settings"],
                    html,
                ));
                continue;
            }
            let selected = render(&row["effective_settings"]);
            let before = render(base);
            let name = figures::esc(algo);
            if html {
                body.push_str(&format!("<tr><td>{name}</td><td>{run}</td><td>{label}</td><td>{before}</td><td><b>{selected}</b></td></tr>"));
            } else {
                body.push_str(&format!(
                    "| {name} | {run} | {label} | {before} | {selected} |\n"
                ));
            }
        }
    }
    if body.is_empty() {
        return body;
    }
    if !html {
        return format!("## 拟合参数与调参结果\n\n| 模型 | 拟合 | 参数 | 调参前 | 实际采用 |\n|---|---|---|---|---|\n{body}\n## 折外评分\n\n");
    }
    format!("<section><h2>拟合参数与调参结果</h2><p>启用调参时，每折仅使用该折训练集选择参数。投影时请核对所用的拟合。</p><div class=scroll><table><tr><th>模型</th><th>拟合</th><th>参数</th><th>调参前</th><th>实际采用</th></tr>{body}</table></div></section>")
}

// Named searches may change several independent fields in a single fit.
fn search_rows(
    algo: &str,
    run: &str,
    entry: &serde_json::Value,
    base: &serde_json::Value,
    effective: &serde_json::Value,
    html: bool,
) -> String {
    let mut text = String::new();
    let escape = |s: &str| {
        figures::esc(s)
            .replace('|', "&#124;")
            .replace(['\n', '\r'], " ")
    };
    let name = escape(algo);
    let mut add = |field: &str, original: &str, selected: &str| {
        let (field, original, selected) = (escape(field), escape(original), escape(selected));
        if html {
            text.push_str(&format!(
                "<tr><td>{name}</td><td>{run}</td><td>{field}</td><td>{original}</td><td>{selected}</td></tr>"
            ));
        } else {
            text.push_str(&format!(
                "| {name} | {run} | {field} | {original} | {selected} |\n"
            ));
        }
    };
    let audit = &entry["search"];
    let budget = format!(
        "共 {} 组，预算 {} 组",
        audit["combinations"], audit["budget"]
    );
    let done = format!(
        "已试 {} 组，跳过 {} 组，内层 {} 折",
        audit["attempted"], audit["skipped"], entry["folds"]
    );
    add("联合调参", &budget, &done);
    if let Some(keys) = entry["chosen"].as_object() {
        for key in keys.keys() {
            add(
                key,
                &search_value(algo, base, key),
                &search_value(algo, effective, key),
            );
        }
    }
    if let Some(trials) = entry["candidates"].as_array() {
        for trial in trials {
            if let Some(error) = trial["error"].as_str() {
                add("未入选", &trial["value"].to_string(), error);
            }
        }
    }
    text
}

fn search_value(algo: &str, cfg: &serde_json::Value, key: &str) -> String {
    if matches!(algo, "RF" | "RFd") && key == "depth" && cfg["tree"]["rf_reference"] == true {
        return match &cfg["tree"]["rf_depth_limit"] {
            serde_json::Value::Null => "无限制".into(),
            value => value.to_string(),
        };
    }
    let v = cfg
        .get(key)
        .or_else(|| cfg["tree"].get(key))
        .or_else(|| cfg["parameters"].get(key));
    match v {
        None => "未记录".into(),
        Some(serde_json::Value::Null) => "自动".into(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(x) => x.to_string(),
    }
}
