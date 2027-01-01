use super::figures::CSS;
use super::*;
use std::fmt::Write as _;

mod predictor_qc;

#[derive(Clone, Debug)]
pub struct Preparation {
    pub validation_ready: bool,
    pub issues: Vec<String>,
    pub jobs: usize,
    pub records: usize,
    pub presences: usize,
}

impl Preparation {
    fn block(&mut self, name: &str, issue: &str) {
        self.validation_ready = false;
        self.issues.push(format!("{name} · {issue}"));
    }

    /// Return a verified check, preserving the latest job's counts and every blocker.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        let file = dir.join("preparation.json");
        if !file.try_exists()? {
            return Ok(None);
        }
        let audit = archive::json_file(&file)?;
        if audit["status"] != "prepared" || !audit["artifacts_sha256"].is_string() {
            return Err("SDMFLOW_BAD_PREPARATION".into());
        }
        archive::verify_outputs(dir, &audit)?;
        let jobs = audit["jobs"].as_array().ok_or("SDMFLOW_BAD_PREPARATION")?;
        let last = jobs.last().ok_or("SDMFLOW_BAD_PREPARATION")?;
        let mut check = Self {
            validation_ready: audit["validation_ready"] == true,
            issues: Vec::new(),
            jobs: jobs.len(),
            records: last["n"].as_u64().ok_or("SDMFLOW_BAD_PREPARATION")? as usize,
            presences: last["presences"].as_u64().unwrap_or(0) as usize,
        };
        if check.presences > check.records {
            return Err("SDMFLOW_BAD_PREPARATION".into());
        }
        for job in jobs {
            if let Some(issue) = job["validation_issue"].as_str() {
                check.block(job["name"].as_str().unwrap_or("未知任务"), issue);
            }
        }
        if !check.validation_ready && check.issues.is_empty() {
            check
                .issues
                .push("归档无法确认训练条件，请重新核查分折".into());
        }
        Ok(Some(check))
    }
}

fn rows_csv(file: &Path, names: &[String], rows: &[Record]) -> Result<()> {
    let mut table = csv::Writer::from_path(file)?;
    let mut headers = [
        "pixel_id",
        "source_row",
        "longitude",
        "latitude",
        "response",
        "fold",
    ]
    .map(String::from)
    .to_vec();
    headers.extend(names.iter().map(|name| format!("var_{name}")));
    table.write_record(headers)?;
    for row in rows {
        let coord = |x: f64| {
            if x.is_finite() {
                x.to_string()
            } else {
                String::new()
            }
        };
        let mut values = vec![
            row.id.to_string(),
            row.source.map(|s| s.to_string()).unwrap_or_default(),
            coord(row.lon),
            coord(row.lat),
            row.y.to_string(),
            row.fold.to_string(),
        ];
        values.extend(row.x.iter().map(f64::to_string));
        table.write_record(values)?;
    }
    table.flush()?;
    Ok(())
}

pub(super) fn masks(
    file: &Path,
    p: &Project,
    rows: &[Record],
    k: usize,
    design: &spatial_cv::Design,
) -> Result<()> {
    let mut table = csv::Writer::from_path(file)?;
    let group = if p.response == "presence" {
        format!("_PA{}", p.pa_column)
    } else {
        "_allData".into()
    };
    let mut headers = vec!["pixel_id".to_owned(), "source_row".into()];
    headers.extend((1..=k).map(|i| format!("{group}_RUN{i}")));
    headers.push(format!("{group}_allRun"));
    table.write_record(headers)?;
    for (index, row) in rows.iter().enumerate() {
        let mut line = vec![
            row.id.to_string(),
            row.source.map(|s| s.to_string()).unwrap_or_default(),
        ];
        line.extend((1..=k).map(|i| {
            if design.omitted(index, i) {
                "NA".into()
            } else if row.fold == i {
                "FALSE".to_string()
            } else {
                "TRUE".to_string()
            }
        }));
        line.push("TRUE".into());
        table.write_record(line)?;
    }
    table.flush()?;
    Ok(())
}

pub fn prepare(p: &Project, out: &Path, progress: &Progress) -> Result<Preparation> {
    let _precision = execution::numeric_context();
    if out.try_exists()? {
        return Err("SDMFLOW_OUTPUT_EXISTS: 输出目录已存在".into());
    }
    progress.step("检查记录表与环境变量")?;
    p.validate_for(true)?;
    projection::preflight(p)?;
    let species = splits::check_input(p)?;
    let mut plan = p.clone();
    plan.prediction_stacks.clear();
    plan.projection_members.clear();
    portable::absolute_inputs(&mut plan)?;
    plan.cv_repetitions = splits::count(&plan)?;
    background::resolve(&mut plan);
    plan.validate_for(true)?;
    let before = sources(&plan)?;
    let count = plan.pa_repetitions * plan.cv_repetitions;
    let staging = tempfile::Builder::new()
        .prefix(".partial-prepare-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let root = staging.path();
    let mut index = Vec::new();
    let mut result = Preparation {
        jobs: count,
        validation_ready: true,
        issues: Vec::new(),
        records: 0,
        presences: 0,
    };
    let mut doc = format!(
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'"><title>Sdmflow 数据核查</title><style>{CSS}</style><header><h1>数据与分折核查</h1><p>{}　·　{} 组任务　·　未训练模型</p></header><p>TRUE 表示训练，FALSE 表示留出。折号 0 对应仅参与训练的记录。各组样本可能重叠，请勿把行数相加作为独立样本数。</p><table><tr><th>任务</th><th>记录数</th><th>留出数</th><th>独立评估</th><th>分折状态</th><th>核查文件</th></tr>"#,
        figures::esc(&species),
        count
    );
    for pa in 0..plan.pa_repetitions {
        for cv in 0..plan.cv_repetitions {
            let mut job = if count == 1 {
                plan.clone()
            } else {
                replicate(&plan, pa, cv)
            };
            if count == 1 {
                let column = job.cv_column;
                splits::resolve(&mut job, column);
            }
            let name = format!("PA{}_RUN{}", job.pa_column, job.cv_column);
            progress.step(format!("整理 {name} 的环境与验证数据"))?;
            let folder = if count == 1 {
                root.to_path_buf()
            } else {
                root.join(&name)
            };
            if count > 1 {
                fs::create_dir(&folder)?;
            }
            let data = collect_samples(&job, progress)?;
            let issue = data
                .design
                .check(&job, &data.names, &data.rows, data.k)
                .and_then(|_| {
                    background::check_levels(&job, &data.names, &data.rows, &data.external)
                })
                .and_then(|_| {
                    screening::export(
                        &folder,
                        &job,
                        &data.names,
                        &data.rows,
                        data.k,
                        true,
                        &data.design,
                    )
                })
                .err()
                .map(|e| e.to_string());
            if let Some(reason) = issue.as_deref() {
                result.block(&name, reason);
            }
            result.records = data.rows.len();
            result.presences = data.n_pres;
            rows_csv(&folder.join("samples.csv"), &data.names, &data.rows)?;
            if !data.external.is_empty() {
                rows_csv(&folder.join("evaluation.csv"), &data.names, &data.external)?;
            }
            masks(
                &folder.join("calibration.csv"),
                &job,
                &data.rows,
                data.k,
                &data.design,
            )?;
            progress.step(format!("核查 {name} 各折训练样本的环境预测变量"))?;
            predictor_qc::write(&folder, &name, &job, &data, progress)?;
            data.design
                .write(&folder, &job, &data.rows, data.k, progress)?;
            export_exclusions(&folder, &data.dropped, &data.excluded_tests)?;
            data.env_audit.write(&folder)?;
            background::write_rows(&folder, &data.rows, &job, &data.protected)?;
            let mut table = csv::Writer::from_path(folder.join("partitions.csv"))?;
            table.write_record([
                "fold",
                "train",
                "validation",
                "train_positive",
                "validation_positive",
            ])?;
            for k in 1..=data.k {
                let held = data.rows.iter().filter(|r| r.fold == k).count();
                let positive = data
                    .rows
                    .iter()
                    .filter(|r| r.fold == k && r.y == 1.)
                    .count();
                let (training, training_positive) = data
                    .design
                    .training(&data.rows, k)
                    .fold((0usize, 0usize), |(n, pos), r| {
                        (n + 1, pos + usize::from(r.y == 1.))
                    });
                table.serialize((
                    k,
                    training,
                    held,
                    job.binary().then_some(training_positive),
                    job.binary().then_some(positive),
                ))?;
            }
            table.flush()?;
            drop(table);
            fs::write(
                folder.join("project.json"),
                serde_json::to_vec_pretty(&job)?,
            )?;
            let prefix = if count == 1 {
                String::new()
            } else {
                format!("{name}/")
            };
            let held = data.rows.iter().filter(|r| r.fold != 0).count();
            let status = issue
                .as_ref()
                .map(|e| format!("<span class=bad>{}</span>", figures::esc(e)))
                .unwrap_or_else(|| "通过".into());
            let _ = write!(
                doc,
                r#"<tr><td>{name}</td><td>{}</td><td>{held}</td><td>{}</td><td>{status}</td><td><a href="{prefix}samples.csv">记录</a>　<a href="{prefix}calibration.csv">训练掩码</a>　<a href="{prefix}partitions.csv">折统计</a>　<a href="{prefix}predictor_summary.csv">变量与 VIF</a>　<a href="{prefix}predictor_correlations.csv">相关性</a></td></tr>"#,
                result.records,
                data.external.len()
            );
            index.push(json!({"name":name,"cv":job.cv,"folds":data.k,"n":result.records,"held_out":held,"evaluation":data.external.len(),
                "presences":job.binary().then_some(data.n_pres),"excluded":data.dropped,"excluded_evaluation":data.excluded_tests,"training_only_for_levels":data.protected,"validation_issue":issue,
                "predictor_qc":{"partition":"training","summary":format!("{prefix}predictor_summary.csv"),"correlations":format!("{prefix}predictor_correlations.csv")}}));
        }
    }
    doc.push_str("</table><p>分折检查评估训练与验证记录数量及必要类别。此步骤不拟合模型，也不会生成适生性图或评估分数。</p>");
    doc.push_str("<section><h2>训练折内的变量诊断</h2><p>各折只使用实际训练行，包含训练专用记录。留出、缓冲排除和外部评估记录不参与。每行等权，标准差的分母为样本数减一。Pearson 相关系数和方差膨胀因子（VIF）仅针对非常量连续变量。每个 VIF 以其他合格变量和截距为参照。</p><p>categorical 为分类变量，constant 为常量。insufficient_rows 表示样本不足，collinear 表示检测到线性依赖，numerical_issue 表示数值计算不可靠。空值不作零解释。诊断不会自动删减变量。</p></section>");
    if count > 1 {
        background::join(root, &plan)?;
        joined_masks(root, &plan, progress)?;
        doc.push_str("<p><a href=\"calibration.csv\">全部分折训练掩码</a>。NA 表示该记录未进入相应任务。</p>");
        if plan.response == "presence" {
            doc.push_str("<p><a href=\"pa_table.csv\">各背景组的联合掩码</a></p>");
        }
    }
    fs::write(root.join("project.json"), serde_json::to_vec_pretty(&plan)?)?;
    fs::write(root.join("report.html"), doc)?;
    if before != sources(&plan)? {
        return Err("SDMFLOW_SOURCE_CHANGED".into());
    }
    fs::write(
        root.join("preparation.json"),
        serde_json::to_vec_pretty(
            &json!({"status":"prepared","validation_ready":result.validation_ready,
        "species":species,"jobs":index,"input_sha256":before}),
        )?,
    )?;
    archive::seal(root, "preparation.json", progress)?;
    progress.check()?;
    fs::rename(root, out)?;
    Ok(result)
}

// Keep one small entry per actual row and task. A row outside a background set
// is neither a training point nor a validation point for that set.
pub(super) fn joined_masks(root: &Path, p: &Project, progress: &Progress) -> Result<()> {
    let mut headers = vec!["pixel_id".to_owned(), "source_row".into()];
    let mut columns = Vec::new();
    let mut samples = BTreeMap::<u32, String>::new();
    for pa in 1..=p.pa_repetitions {
        let name = if p.response == "presence" {
            format!("_PA{pa}")
        } else {
            "_allData".into()
        };
        let mut offset = 0;
        for cv in 1..=p.cv_repetitions {
            progress.check()?;
            let part = root.join(format!("PA{pa}_RUN{cv}"));
            let mut reader = csv::Reader::from_path(part.join("calibration.csv"))?;
            let len = reader
                .headers()?
                .len()
                .checked_sub(3)
                .ok_or("SDMFLOW_BAD_RUNS")?;
            if len == 0 || len > 30 {
                return Err("SDMFLOW_BAD_RUNS".into());
            }
            headers.extend((1..=len).map(|j| format!("{name}_RUN{}", offset + j)));
            offset += len;
            let mut entries = Vec::new();
            for item in reader.records() {
                let row = item?;
                let id = row[0].parse::<u32>()?;
                let src = samples.entry(id).or_insert_with(|| row[1].to_owned());
                if src.as_str() != &row[1] {
                    return Err("SDMFLOW_PA_INCONSISTENT".into());
                }
                let mut bits = 0u32;
                let mut missing = 0u32;
                for i in 0..len {
                    match &row[i + 2] {
                        "TRUE" => bits |= 1 << i,
                        "FALSE" => {}
                        "NA" if p.cv_buffer_km > 0. && len > 1 => missing |= 1 << i,
                        _ => return Err("SDMFLOW_BAD_MASK_CELL".into()),
                    }
                }
                entries.push((id, bits, missing));
            }
            entries.sort_unstable_by_key(|r| r.0);
            let append_full = p.cv_buffer_km > 0. || cv == p.cv_repetitions;
            columns.push((len, append_full, entries.into_iter().peekable()));
            if p.cv_buffer_km > 0. {
                headers.push(format!("{name}_RUN{cv}_allRun"));
            }
        }
        if p.cv_buffer_km == 0. {
            headers.push(format!("{name}_allRun"));
        }
    }
    let mut table = csv::Writer::from_path(root.join("calibration.csv"))?;
    table.write_record(headers)?;
    for (id, source) in samples {
        if id % 128 == 0 {
            progress.check()?
        }
        table.write_field(id.to_string())?;
        table.write_field(source)?;
        for (width, last, iter) in &mut columns {
            let present = iter.peek().is_some_and(|r| r.0 == id);
            let (_, bits, missing) = if present {
                iter.next().unwrap()
            } else {
                (id, 0, u32::MAX)
            };
            for j in 0..*width {
                table.write_field(if missing & (1 << j) != 0 {
                    "NA"
                } else if (bits & (1 << j)) != 0 {
                    "TRUE"
                } else {
                    "FALSE"
                })?;
            }
            if *last {
                table.write_field(if present { "TRUE" } else { "NA" })?;
            }
        }
        table.write_record(None::<&[u8]>)?;
    }
    table.flush()?;
    Ok(())
}

pub(super) fn batch_report(root: &Path, p: &Project, index: &[serde_json::Value]) -> Result<()> {
    let mut doc = format!(
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'"><title>Sdmflow 重复任务</title><style>{CSS}</style><header><h1>重复建模与验证</h1>"#,
    );
    let _ = write!(
        doc,
        "<p>共 {} 项任务　·　每组 {} 次验证　·　集成方法 {}</p></header>",
        index.len(),
        p.cv_repetitions,
        figures::esc(&p.ensemble)
    );
    doc.push_str(r#"<p><a href="statistics.html">分组统计与指标说明</a>　<a href="summary.csv">逐次评分</a>　<a href="calibration.csv">训练掩码矩阵</a>　<a href="runs.json">运行清单</a>"#);
    if p.response == "presence" {
        doc.push_str(r#"　<a href="pa_table.csv">背景组清单</a>"#);
    }
    let (first, second) = p.keys();
    let _=write!(doc,"</p><table><tr><th>任务</th><th>拟合算法</th><th>{first}</th><th>{second}</th><th>结果</th></tr>");
    for item in index {
        let models: Vec<String> = serde_json::from_value(item["models"].clone())?;
        let dir = figures::esc(item["directory"].as_str().ok_or("SDMFLOW_BAD_RUNS")?);
        let fmt = |metric: &str| {
            item["metrics"][metric]
                .as_f64()
                .map_or("—".into(), |v| format!("{v:.4}"))
        };
        let _ = write!(
            doc,
            r#"<tr><td>{dir}</td><td>{}</td><td>{}</td><td>{}</td><td><a href="{dir}/report.html">诊断报告</a>　<a href="{dir}/fitted_models.csv">拟合清单</a></td></tr>"#,
            figures::esc(&models.join(", ")),
            fmt(first),
            fmt(second)
        );
    }
    doc.push_str("</table><p>各任务可能使用重叠的记录，不能将这些分数视为独立的重复观测。矩阵中 TRUE 为训练，FALSE 为验证，NA 为未纳入该背景组。</p>");
    fs::write(root.join("report.html"), doc)?;
    Ok(())
}
