//! 保留有限预测，同时明确区分达到迭代上限、满足停止准则和旧档案缺少证据。
use super::*;
use sdmflow_engine::options::MAXNET_TOLERANCE;
use serde_json::Value;

pub(super) fn diagnostic(fit: &Fitted) -> Option<Value> {
    match fit {
        Fitted::Selected { fit, .. }
        | Fitted::Expanded { fit, .. }
        | Fitted::Calibrated { fit, .. } => diagnostic(fit),
        Fitted::Spline(s) => s.mars_convergence(),
        Fitted::MaximumEntropy(f) => {
            let (iterations, converged, change) = f.convergence();
            if f.is_glmnet_path() {
                return Some(json!({
                    "solver":"glmnet","path_levels":200,"iterations":iterations,"limit":f.iteration_limit(),
                    "criterion":"relative_binomial_deviance_step","tolerance":1e-7,
                    "converged":converged,"final_change":change,
                    "feature_classes":f.feature_classes(),"feature_count":f.feature_count(),
                    "adaptive_restart":false,"restarts":0,"status":"converged"
                }));
            }
            Some(
                json!({"iterations":iterations,"limit":f.iteration_limit(),"tolerance":MAXNET_TOLERANCE,"converged":converged,"final_change":change,
                "criterion":"max_absolute_coefficient_change","earliest_check":22,
                "feature_classes": f.feature_classes(), "feature_count": f.feature_count(),
                "adaptive_restart": f.restart_count().is_some(), "restarts":f.restart_count().unwrap_or(0),
                "status":match converged{Some(true)=>"converged",Some(false)=>"iteration_limit",None=>"legacy_unknown"}}),
            )
        }
        _ => None,
    }
}
#[derive(Serialize, Deserialize)]
struct Warning {
    run: String,
    member: String,
    status: String,
    iterations: Option<usize>,
    limit: Option<usize>,
    final_change: Option<f64>,
    tolerance: Option<f64>,
    #[serde(default)]
    solver: String,
    #[serde(default)]
    boundary_rows: Option<usize>,
    #[serde(default)]
    training_rows: Option<usize>,
}
fn add(list: &mut Vec<Warning>, member: String, v: &Value) {
    if v.is_null() || v["converged"] == true && v["needs_review"] != true {
        return;
    }
    list.push(Warning {
        run: String::new(),
        member,
        status: v["status"].as_str().unwrap_or("legacy_unknown").to_string(),
        iterations: v["iterations"].as_u64().map(|n| n as usize),
        limit: v["limit"].as_u64().map(|n| n as usize),
        final_change: v["final_change"].as_f64(),
        tolerance: v["tolerance"].as_f64(),
        solver: v["solver"].as_str().unwrap_or("native").into(),
        boundary_rows: v["boundary_rows"].as_u64().map(|v| v as usize),
        training_rows: v["training_rows"].as_u64().map(|v| v as usize),
    });
}
fn warning_text(list: &[Warning]) -> String {
    let mut limits = BTreeMap::new();
    let mut unknown = 0;
    let mut boundary = 0;
    let mut failed = 0;
    for warning in list {
        if warning.status == "boundary_fit" {
            boundary += 1
        } else if warning.status == "not_converged" {
            failed += 1
        } else if warning.status == "iteration_limit" {
            if let Some(limit) = warning.limit {
                let source = if warning.solver == "stabilized_irls" {
                    "MARS"
                } else {
                    "MAXNET"
                };
                *limits.entry((source, limit)).or_insert(0usize) += 1;
            } else {
                unknown += 1;
            }
        } else {
            unknown += 1;
        }
    }
    let mut text = String::new();
    if boundary > 0 {
        text.push_str(&format!("MARS 有 {boundary} 次拟合已收敛，但存在训练记录的 logit 绝对值超过 30，预测可能饱和或发生分离，请检查边界样本。"));
    }
    for ((source, limit), count) in limits {
        text.push_str(&format!(
            "{source} 有 {count} 次拟合达到 {limit} 次迭代上限，未满足停止判据。"
        ));
    }
    if failed > 0 {
        text.push_str(&format!("MARS 有 {failed} 次拟合未满足停止条件。"));
    }
    if unknown > 0 {
        text.push_str(&format!(
            "另有 {unknown} 次拟合缺少停止记录，无法确认是否收敛。"
        ));
    }
    text.push_str("已保留有限预测，请核查后再用于推断。");
    text
}

fn save(root: &Path, list: &[Warning]) -> Result<()> {
    if list.is_empty() {
        return Ok(());
    }
    let mut w = csv::Writer::from_path(root.join("convergence_warnings.csv"))?;
    for r in list {
        w.serialize(r)?;
    }
    w.flush()?;
    let path = root.join("report.html");
    let text = fs::read_to_string(&path)?;
    let note = warning_text(list);
    let banner = format!(
        r#"</header><section><h2>收敛提示</h2><p class="bad">{note}</p><a href="convergence_warnings.csv">查看模型、折号、停止记录和边界行数</a></section>"#
    );
    fs::write(path, text.replacen("</header>", &banner, 1))?;
    if root.join("report.md").is_file() {
        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(root.join("report.md"))?;
        writeln!(
            f,
            "\n## 模型收敛提示\n\n{note}\n\n[查看明细](convergence_warnings.csv)"
        )?;
    }
    Ok(())
}
fn entries(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

pub(super) fn training(dir: &Path, report: &Value) -> Result<()> {
    let mut list = vec![];
    for name in ["MAXNET", "MARS"] {
        let Some(model) = report.get(name) else {
            continue;
        };
        add(&mut list, format!("allRun_{name}"), &model["convergence"]);
        for fold in entries(&model["folds"]) {
            add(
                &mut list,
                format!("RUN{}_{name}", fold["fold"]),
                &fold["convergence"],
            )
        }
        for run in entries(&model["tuning"]) {
            for candidate in entries(&run["candidates"]) {
                let prefix = format!("RUN{}_{name}_{}", run["holdout"], candidate["value"]);
                for stop in entries(&candidate["convergence"]) {
                    add(
                        &mut list,
                        format!("{prefix}_inner{}", stop["fold"]),
                        &stop["status"],
                    );
                }
            }
        }
    }
    save(dir, &list)
}
pub(super) fn batch(dir: &Path, index: &[Value]) -> Result<()> {
    let mut list = vec![];
    for row in index {
        let name = row["directory"].as_str().ok_or("SDMFLOW_BAD_RUN")?;
        let file = dir.join(name).join("convergence_warnings.csv");
        if file.try_exists()? {
            for record in csv::Reader::from_path(file)?.deserialize::<Warning>() {
                let mut v = record?;
                v.run = name.to_owned();
                list.push(v);
            }
        }
    }
    save(dir, &list)
}
pub(super) fn group(dir: &Path, b: &Bundle) -> Result<()> {
    let mut list = vec![];
    for (name, fit) in b.names.iter().zip(&b.fits) {
        if let Some(v) = diagnostic(fit) {
            add(&mut list, name.clone(), &v);
        }
    }
    save(dir, &list)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saturation_is_reported_after_convergence_and_distinct_from_a_limit() {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("report.html"),
            "<!doctype html><header>test</header>",
        )
        .unwrap();
        let doc = json!({"MARS":{"convergence":{"solver":"stabilized_irls","converged":true,"needs_review":true,
            "iterations":13,"limit":120,"status":"boundary_fit","training_rows":104,"boundary_rows":3,"tolerance":1e-9},
            "folds":[{"fold":1,"convergence":{"solver":"stabilized_irls","converged":true,"needs_review":false,"status":"converged"}}]}});
        training(root.path(), &doc).unwrap();
        let mut reader =
            csv::Reader::from_path(root.path().join("convergence_warnings.csv")).unwrap();
        let rows = reader
            .deserialize::<BTreeMap<String, String>>()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["member"], "allRun_MARS");
        assert_eq!(rows[0]["status"], "boundary_fit");
        assert_eq!(rows[0]["boundary_rows"], "3");
        let html = fs::read_to_string(root.path().join("report.html")).unwrap();
        assert!(
            html.contains("饱和")
                && !html.contains("MAXNET")
                && !html.contains("达到 120 次迭代上限")
        );
    }
}

#[test]
fn nested_mars_review_is_not_silently_lost() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("report.html"), "<header>run</header>").unwrap();
    let data = json!({"MARS":{"tuning":[{"holdout":3,"candidates":[{"value":2,"convergence":[{"fold":1,"status":{"solver":"stabilized_irls","converged":true,"needs_review":true,"status":"boundary_fit","training_rows":90,"boundary_rows":21}}]}]}]}});
    training(dir.path(), &data).unwrap();
    let rows = fs::read_to_string(dir.path().join("convergence_warnings.csv")).unwrap();
    assert!(rows.contains("RUN3_MARS_2_inner1"));
}
