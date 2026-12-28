//! 保留有限预测，同时明确区分达到迭代上限、满足停止准则和旧档案缺少证据。
use super::*;
use serde_json::Value;

pub(super) fn diagnostic(fit: &Fitted) -> Option<Value> {
    match fit {
        Fitted::Expanded { fit, .. } | Fitted::Calibrated { fit, .. } => diagnostic(fit),
        Fitted::MaximumEntropy(f) => {
            let (iterations, converged, change) = f.convergence();
            Some(
                json!({"iterations":iterations,"limit":600,"tolerance":1e-6,"converged":converged,"final_change":change,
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
    iterations: usize,
    limit: usize,
    final_change: Option<f64>,
    tolerance: f64,
}
fn add(list: &mut Vec<Warning>, member: String, v: &Value) {
    if v.is_null() || v["converged"] == true {
        return;
    }
    list.push(Warning {
        run: String::new(),
        member,
        status: v["status"].as_str().unwrap_or("legacy_unknown").to_string(),
        iterations: v["iterations"].as_u64().unwrap_or(600) as usize,
        limit: 600,
        final_change: v["final_change"].as_f64(),
        tolerance: 1e-6,
    });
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
    let note=format!("MAXNET 有 {} 次拟合达到 600 次迭代上限。未达到停止条件或旧档案无法确认。已保留有限预测，请核查后再用于推断。",list.len());
    let banner = format!(
        r#"</header><section><h2>收敛提示</h2><p class="bad">{note}</p><a href="convergence_warnings.csv">查看模型、折号和末步最大参数变化</a></section>"#
    );
    fs::write(path, text.replacen("</header>", &banner, 1))?;
    if root.join("report.md").is_file() {
        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(root.join("report.md"))?;
        writeln!(
            f,
            "\n## MAXNET 收敛提示\n\n{note}\n\n[查看明细](convergence_warnings.csv)"
        )?;
    }
    Ok(())
}
pub(super) fn training(dir: &Path, report: &Value) -> Result<()> {
    let Some(model) = report.get("MAXNET") else {
        return Ok(());
    };
    let mut list = vec![];
    add(&mut list, "allRun_MAXNET".into(), &model["convergence"]);
    if let Some(folds) = model["folds"].as_array() {
        for f in folds {
            add(
                &mut list,
                format!("RUN{}_MAXNET", f["fold"]),
                &f["convergence"],
            );
        }
    }
    if let Some(runs) = model["tuning"].as_array() {
        for run in runs {
            if let Some(candidates) = run["candidates"].as_array() {
                for candidate in candidates {
                    if let Some(stops) = candidate["convergence"].as_array() {
                        for stop in stops {
                            add(
                                &mut list,
                                format!(
                                    "RUN{}_MAXNET_{}_inner{}",
                                    run["holdout"], candidate["value"], stop["fold"]
                                ),
                                &stop["status"],
                            );
                        }
                    }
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
