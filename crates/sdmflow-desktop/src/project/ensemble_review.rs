//! 保存筛选组自身的预测与评分。基础集成的折外分数不参与本模块的计算。
use super::*;
use serde_json::Value;
use std::fmt::Write as _;
pub(super) mod criterion;
mod outputs;
mod pooled;
mod scoring;
pub(super) use pooled::Budget;
pub(super) mod scene;
use outputs::{Members, Outputs};

pub(super) struct Source {
    pub dir: PathBuf,
    pub fold: usize,
    pub algo: String,
}
#[derive(Default)]
struct Pairs {
    observed: Vec<f64>,
    predicted: Vec<f64>,
}
impl Pairs {
    fn add(&mut self, y: f64, v: f64) {
        self.observed.push(y);
        self.predicted.push(v);
    }
    fn stats(&self, p: &Project, classes: usize, variables: usize, empty: &str) -> Result<Value> {
        let n = self.observed.len();
        let reason = if n == 0 {
            Some(empty)
        } else if p.binary() && !(self.observed.contains(&1.) && self.observed.contains(&0.)) {
            Some("single_class")
        } else {
            None
        };
        if let Some(message) = reason {
            return Ok(json!({"n":n,"raw":null,"reason":message}));
        }
        let mut scores = if p.binary() || p.factor() {
            p.measure(&self.observed, &self.predicted, classes)?
        } else {
            json!({"raw":evaluation::numeric(&self.observed,&self.predicted,variables)?})
        };
        scores["n"] = json!(n);
        Ok(scores)
    }
}
fn number(row: &csv::StringRecord, col: usize) -> Result<f64> {
    Ok(row
        .get(col)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .ok_or("SDMFLOW_BAD_EVALUATION_VALUE")?)
}
pub(super) fn aggregate(p: &Project, b: &Bundle, preds: &[f64]) -> Result<f64> {
    archive::verify_values(p, preds)?;
    let v = match (&b.reference, p.ensemble.as_str()) {
        (Some(weights), "EMwmean") => ensemble::weighted_prediction(preds, weights, p.binary())?,
        _ => p.aggregate(preds, &b.weights, &b.cutoffs)?,
    };
    archive::verify_values(p, &[v])?;
    Ok(v)
}
type Output = csv::Writer<File>;
fn line(out: &mut Output, part: &str, source: &str, id: &str, y: f64, v: f64) -> Result<()> {
    out.serialize((part, source, id, y, v))?;
    Ok(())
}

struct Evaluation {
    input: csv::StringRecordsIntoIter<File>,
    fold: bool,
    column: usize,
}
impl Evaluation {
    fn open(s: &Source) -> Result<Self> {
        let fold = s.fold != 0;
        let path = if fold {
            s.dir
                .join(format!("folds/RUN{}/{}/predictions.csv", s.fold, s.algo))
        } else {
            s.dir.join("external.csv")
        };
        let mut r = csv::Reader::from_path(path)?;
        let col = if fold { "prediction" } else { &s.algo };
        let column = r
            .headers()?
            .iter()
            .position(|v| v == col)
            .ok_or("SDMFLOW_EXTERNAL_COLUMNS")?;
        Ok(Self {
            input: r.into_records(),
            fold,
            column,
        })
    }
    fn next(&mut self, progress: &Progress) -> Result<Option<(String, String, f64, f64)>> {
        for row in self.input.by_ref() {
            progress.check()?;
            let r = row?;
            if self.fold && r.get(0) != Some("evaluation") {
                continue;
            }
            let src = if self.fold { 2 } else { 0 };
            return Ok(Some((
                r.get(src).ok_or("SDMFLOW_EXTERNAL_SOURCE")?.into(),
                r.get(1).ok_or("SDMFLOW_EXTERNAL_ID")?.into(),
                number(&r, if self.fold { 3 } else { 2 })?,
                number(&r, self.column)?,
            )));
        }
        Ok(None)
    }
}

// This entry point is used only by the legacy full-refit grouping path,
// which cannot contribute any held-out rows.
pub(super) fn write(
    dir: &Path,
    p: &Project,
    b: &Bundle,
    sources: &[Source],
    progress: &Progress,
) -> Result<Value> {
    write_budgeted(dir, p, b, sources, progress, &mut Budget::default())
}

pub(super) fn write_budgeted(
    dir: &Path,
    p: &Project,
    b: &Bundle,
    sources: &[Source],
    progress: &Progress,
    budget: &mut Budget,
) -> Result<Value> {
    let mut out = csv::Writer::from_path(dir.join("group_predictions.csv"))?;
    out.write_record([
        "partition",
        "source_row",
        "pixel_id",
        "response",
        "prediction",
    ])?;
    let mut cal = Pairs::default();
    let mut val = Pairs::default();
    let mut ext = Pairs::default();
    let coeff = b.reference.as_ref().unwrap_or(&b.weights);
    let participants = (0..sources.len())
        .filter(|&i| p.ensemble != "EMwmean" || coeff[i] > 0.)
        .collect::<Vec<_>>();
    let selection = archive::json_file(&dir.join("members.json"))?;
    let mut outputs = Outputs::open(dir)?;
    let mut reference =
        (p.binary() && selection["mode"] == "reference").then(scoring::Reference::default);
    let members = Members::new(p, b, participants.clone(), &selection)?;
    let mut subset = Vec::with_capacity(participants.len());
    let first = &sources[*participants.first().ok_or("SDMFLOW_NO_EFFECTIVE_MEMBER")?].dir;
    let common = participants.iter().all(|&i| sources[i].dir == *first);
    let mut k = 2usize;
    // 在同一份训练样本表中，只对所有成员共同见过或共同留出的行评分。
    if common {
        let folds = participants.iter().map(|&i| sources[i].fold);
        let mut roles = spatial_cv::ArchiveRoles::open(p, first, folds)?;
        let mut rows = csv::Reader::from_path(first.join("samples.csv"))?;
        let header = rows.headers()?;
        for (j, v) in b.variables.iter().enumerate() {
            if header.get(6 + j) != Some(format!("var_{v}").as_str()) {
                return Err("SDMFLOW_SAMPLE_VARIABLE_ORDER".into());
            }
        }
        let mut x = vec![0.; b.variables.len()];
        let mut preds = vec![0.; b.fits.len()];
        for (i, line_in) in rows.records().enumerate() {
            if i % 128 == 0 {
                progress.check()?;
            }
            let r = line_in?;
            if roles.omitted(&r)? {
                continue;
            }
            let fold: usize = r[5].parse()?;
            let y = number(&r, 4)?;
            if p.factor() {
                k = k.max(y as usize + 1);
            }
            let held = participants
                .iter()
                .filter(|&&i| fold > 0 && sources[i].fold == fold)
                .count();
            if held != 0 && held != participants.len() {
                continue;
            }
            for (j, v) in x.iter_mut().enumerate() {
                *v = number(&r, 6 + j)?;
            }
            for (j, model) in b.fits.iter().enumerate() {
                preds[j] = model.predict(&x);
            }
            let v = aggregate(p, b, &preds)?;
            let part = if held == 0 {
                cal.add(y, v);
                "calibration"
            } else {
                val.add(y, v);
                "validation"
            };
            line(&mut out, part, &r[1], &r[0], y, v)?;
            subset.clear();
            subset.extend(participants.iter().map(|&i| preds[i]));
            outputs.write(
                p,
                &members,
                &subset,
                (part, &r[1], &r[0]),
                (Some(y), v),
                None,
            )?;
            if let Some(scores) = &mut reference {
                scores.append(part, y, members.reference(p, &subset, false))?;
            }
        }
        roles.finish()?;
    }
    // 外部表在不同运行间必须逐行同源，严禁按位置盲拼。
    if p.evaluation.is_some() {
        let mut readers = sources
            .iter()
            .map(Evaluation::open)
            .collect::<Result<Vec<_>>>()?;
        let mut values = vec![0.; readers.len()];
        loop {
            let Some((source, id, y, pred)) = readers[0].next(progress)? else {
                break;
            };
            values[0] = pred;
            for (j, r) in readers.iter_mut().enumerate().skip(1) {
                let (s, key, truth, v) = r.next(progress)?.ok_or("SDMFLOW_EXTERNAL_LENGTH")?;
                if (s.as_str(), key.as_str(), truth) != (source.as_str(), id.as_str(), y) {
                    return Err("SDMFLOW_EXTERNAL_MISMATCH".into());
                }
                values[j] = v;
            }
            let v = aggregate(p, b, &values)?;
            if p.factor() {
                k = k.max(1 + y as usize).max(1 + v as usize);
            }
            ext.add(y, v);
            line(&mut out, "evaluation", &source, &id, y, v)?;
            subset.clear();
            subset.extend(participants.iter().map(|&i| values[i]));
            outputs.write(
                p,
                &members,
                &subset,
                ("evaluation", &source, &id),
                (Some(y), v),
                None,
            )?;
            if let Some(scores) = &mut reference {
                scores.append("evaluation", y, members.reference(p, &subset, true))?;
            }
        }
        for r in readers.iter_mut().skip(1) {
            if r.next(progress)?.is_some() {
                return Err("SDMFLOW_EXTERNAL_LENGTH".into());
            }
        }
        if ext.observed.is_empty() {
            return Err("SDMFLOW_EXTERNAL_MISSING".into());
        }
    }
    out.flush()?;
    let empty = if common {
        "no_common_rows"
    } else {
        "different_training_sets"
    };
    let variables = b.variables.len();
    let custom = p.selection_metric.as_deref() == Some("user");
    let resolved = selection["dataset_decision"]["resolved"]
        .as_str()
        .unwrap_or(&p.selection_dataset);
    let mut report = json!({
        "method":p.ensemble,"cutoff":p.binary().then_some(p.cutoff),
        "scored_output":if p.factor(){"mode"}else{"ensemble"},
        "calibration":cal.stats(p,k,variables,empty)?,
        "validation":val.stats(p,k,variables,empty)?,
        "evaluation":ext.stats(p,k,variables,"no_evaluation_data")?,
        "selection_dataset":resolved,"dataset_decision":selection["dataset_decision"],
        "evaluation_used_for_selection":!custom&&resolved=="evaluation",
        "validation_used_for_selection":!custom&&(resolved=="validation"||resolved=="auto"&&sources.iter().any(|s|s.fold>0)),
        "custom_selection":p.selection_metric.as_deref()==Some("user"),
        "same_training_set":common,"effective_members":participants.len()
    });
    if let Some(mut data) = pooled::write(
        dir,
        p,
        b,
        sources,
        &participants,
        &selection,
        (progress, &mut outputs, budget),
    )? {
        data["validation_used_for_selection"] = report["validation_used_for_selection"].clone();
        data["custom_selection"] = report["custom_selection"].clone();
        report["pooled_oof_used_for_selection"] = report["validation_used_for_selection"].clone();
        report["pooled_oof"] = data;
    }
    report["ensemble_outputs"] = outputs.finish(p)?;
    if let Some(scores) = reference {
        report["reference_scores"] = scores.write(dir, &p.ensemble, progress)?;
    }
    if let Some(info) =
        group_diagnostics::write(dir, p, b, sources, &participants, &selection, progress)?
    {
        report["group_diagnostics"] = info;
    }
    fs::write(
        dir.join("metrics.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    let mut html = start("所选集成组");
    let _=write!(html,"<p>{} · {} · {} 个成员</p></header><section><h2>评分口径</h2><p>只统计全体成员共同的训练行、共同的留出行，以及逐行核验的外部数据。训练评分仅反映拟合情况。参与筛选的验证或外部评分只能作描述。自定义分数的独立性需自行核实。</p>",figures::esc(&p.ensemble),figures::esc(selection["group"].as_str().unwrap_or("")),b.names.len());
    if p.selection_dataset == "biomod" && !custom {
        let label = if resolved == "validation" {
            "验证集"
        } else {
            "校准集"
        };
        write!(html,"<p>biomod2 目录统一规则。在选择成员前，完整目录共 {} 个模型，其中 {} 个有验证得分，本组统一按{}筛选，不逐成员回退。</p>",
            selection["dataset_decision"]["catalog_members"],selection["dataset_decision"]["members_with_validation"],label)?;
    }
    if custom {
        html.push_str("<p>使用用户自定义分数，分数来源及独立性未知。</p>");
    }
    if b.comparison.is_some() && !p.layers.is_empty() && !table::csv(&p.layers) {
        html.push_str("<p>reference_weighted 与 reference_committee 仅用于核对三位小数权重和训练标定投票的历史口径。舍入后超出概率范围记为无数据，不能替代本组主预测。</p>");
    }
    if p.ensemble == "EMfreq" {
        html.push_str("<p>主图展示众数频率，类别评分使用众数类别，不能将频率解释为类别编号。</p>");
    }
    let _ = write!(
        html,
        "<p>筛选指标 {}　阈值 {}　评分数据集 {}　规则 {}</p>",
        figures::esc(selection["metric"].as_str().unwrap_or("默认")),
        valtext(&selection["score_threshold"]),
        figures::esc(&p.selection_dataset),
        figures::esc(selection["mode"].as_str().unwrap_or("默认"))
    );
    html.push_str("<a href=\"group_predictions.csv\">逐条预测</a>　<a href=\"metrics.json\">评分明细</a>　<a href=\"members.json\">筛选明细</a></section>");
    html.push_str(r#"<p><a href="ensemble_outputs.csv">集合方法逐行对照</a>。EMcv 以百分比表示，cv_ratio 为比例。EMci 使用成员数加一的自由度，二元上下界限制在 0 到 1。单成员离散度及零均值变异系数留空。参考加权与投票均独立标记，分类评分用众数。</p>"#);
    if p.ensemble == "EMwmean" && selection["weight_decay_direction"] == "lower_rank_first" {
        html.push_str("<p>衰减比小于 1，评分较低的正权成员获得较大权重；并列成员平分所占名次的权重。请复核成员排序。</p>");
    }
    if selection["reference_weight_status"] == "unavailable_after_rounding" {
        html.push_str("<p>参考权重经三位舍入后无法归一化，参考加权结果留空。正式层仍采用全精度归一化权重。</p>");
    }
    if let Some(scores) = report.get("reference_scores") {
        html.push_str(r#"<p><a href="reference_scores.csv">参考口径评分</a>。成员和集合预测在千分位尺度计算，仅用共同训练行标定阈值。无训练交集时保留原因，未用合并留出或外评补齐。</p>"#);
        if let Some(why) = scores["reason"].as_str() {
            write!(html, "<p>{}</p>", figures::esc(why))?;
        }
    }
    if let Some(oof) = report.get("pooled_oof") {
        html.push_str("<section><h2>合并留出诊断</h2>");
        if oof["status"] == "complete" {
            write!(
                html,
                r#"<p>按源行与像元合并，{} / {} 条记录至少有一名留出成员。按参与成员分为 {} 组。全量模型和没有留出该样本的成员不参与。成员筛选可能已使用验证得分，此统计不作独立外评。</p><p><a href="pooled_oof.csv">逐样本结果</a>　<a href="pooled_oof_members.csv">各组成员与实际系数</a></p>"#,
                oof["n"], oof["unique_samples"], oof["cohorts"]
            )?;
            if oof["importance_status"] == "complete" {
                html.push_str(r#"<p><a href="pooled_oof_importance.csv">合并留出置换重要性</a>。只在留出成员集合完全相同的记录内交换变量值。</p>"#);
            }
        } else {
            write!(html, "<p>未计算合并留出。{}</p>", valtext(&oof["reason"]))?;
        }
        html.push_str("</section>");
    }
    for (field, title) in [
        ("calibration", "共同训练"),
        ("validation", "共同留出"),
        ("evaluation", "外部评估"),
    ] {
        let obj = &report[field];
        let tagged = match field {
            "evaluation" => report["evaluation_used_for_selection"] == true,
            "validation" => report["validation_used_for_selection"] == true,
            _ => false,
        };
        let _ = write!(
            html,
            "<section><h2>{title} · {} 条{}</h2>",
            obj["n"],
            if tagged { " · 参与筛选" } else { "" }
        );
        if let Some(vals) = obj["raw"].as_object() {
            html.push_str("<table><tr><th>指标</th><th>数值</th></tr>");
            for (key, value) in vals {
                let _ = write!(
                    html,
                    "<tr><td>{}</td><td>{}</td></tr>",
                    figures::esc(key),
                    valtext(value)
                );
            }
            html.push_str("</table>");
        } else {
            html.push_str(match obj["reason"].as_str() {
                Some("different_training_sets") => {
                    "成员跨不同背景或验证任务，未合并训练或留出评分。"
                }
                Some("single_class") => "仅含一个类别，无法计算完整评分。",
                Some("no_evaluation_data") => "未指定外部评估表。",
                _ => "成员没有共同分区样本。",
            });
        }
        html.push_str("</section>");
    }
    html.push_str("<section><h2>成员与筛选</h2><p>主方法系数用于本组主预测。均值和投票采用等权，中位数和众数没有固定线性系数。加权系数仅用于附加的 weighted 图层，选择 EMwmean 时也用于主预测。</p><div class=scroll><table><tr><th>成员</th><th>分区</th><th>分数</th><th>主方法系数</th><th>加权系数</th><th>投票截断</th><th>状态</th></tr>");
    if let Some(rows) = selection["selection"].as_array() {
        for row in rows {
            let reason = match row["exclusion"].as_str() {
                Some("sre_auc") => "AUC 加权排除 SRE",
                Some("threshold") => "未达阈值",
                Some("unavailable") => "无分数",
                _ if row["weight_exclusion"] == "sre_auc" => "保留成员图，AUC 加权不计 SRE",
                _ if row["weight_exclusion"] == "zero_weight" => "保留成员图，权重为零",
                _ => "入选",
            };
            let _ = write!(
                html,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{reason}</td></tr>",
                figures::esc(row["name"].as_str().unwrap_or("")),
                figures::esc(row["dataset"].as_str().unwrap_or("")),
                valtext(&row["score"]),
                valtext(&row["primary_weight"]),
                valtext(&row["weight"]),
                valtext(&row["vote_cutoff"])
            );
        }
    } else {
        for name in &b.names {
            let _ = write!(
                html,
                "<tr><td>{}</td><td colspan=6>全数据拟合</td></tr>",
                figures::esc(name)
            );
        }
    }
    html.push_str("</table></div></section>");
    if let Some(info) = report.get("group_diagnostics") {
        group_diagnostics::section(&mut html, info);
    }
    fs::write(dir.join("report.html"), html)?;
    convergence::group(dir, b)?;
    Ok(report)
}
fn valtext(x: &Value) -> String {
    x.as_f64()
        .map(|x| format!("{x:.6}"))
        .unwrap_or_else(|| "—".into())
}
fn start(title: &str) -> String {
    format!(
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline'"><title>{title}</title><style>{}</style><header><h1>{title}</h1>"#,
        figures::CSS
    )
}
pub(super) fn index(dir: &Path, groups: &[Value]) -> Result<()> {
    let count = groups.iter().filter(|g| g["active"] == true).count();
    if count == 0 {
        return Err("SDMFLOW_NO_SELECTED_MEMBERS: 没有规则获得可用成员或正权重".into());
    }
    let primary = if count == 1 {
        let row = groups.iter().find(|g| g["active"] == true).unwrap();
        Some(format!(
            "{}/current/{}",
            row["path"].as_str().unwrap(),
            row["primary"].as_str().unwrap()
        ))
    } else {
        None
    };
    let mut scores = csv::Writer::from_path(dir.join("scores.csv"))?;
    scores.write_record([
        "rule",
        "path",
        "group",
        "selection_metric",
        "method",
        "partition",
        "n",
        "metric",
        "score",
        "used_for_selection",
        "reason",
    ])?;
    let mut html = start("集成结果");
    let _=write!(html,"<p>{count} 个有效组，共 {} 个组合</p></header><section><p>每条规则独立筛选，根目录的投影和折外汇总属于基础集成。各组点击报告查看实际成员、权重和共同样本评分。空白评分表示没有可比样本。参与筛选的数据不能作为独立检验。</p>",groups.len());
    html.push_str(r#"<p><a href="scores.csv">下载各组评分与有效样本数</a></p><p>下表依响应显示 AUCroc、RMSE 或 Accuracy。评分取自共同留出或外部评估行，未使用校准分数填补缺失。</p><div class=scroll><table><tr><th>规则</th><th>筛选</th><th>方法</th><th>分组</th><th>有效 / 入选</th><th>指标</th><th>共同留出</th><th>外部评估</th><th>结果</th></tr>"#);
    for g in groups {
        let text = |field: &str| figures::esc(g[field].as_str().unwrap_or(""));
        let path = text("path");
        let detail = if g["active"] == true {
            format!(
                r#"<a href="{path}/report.html">组报告</a>　<a href="{path}/current/{}">主输出</a>"#,
                text("primary")
            )
        } else {
            format!(
                r#"<a href="{path}/members.json">{}</a>"#,
                if g["reason"] == "no_weight" {
                    "无有效权重"
                } else {
                    "无入选成员"
                }
            )
        };
        let data = &g["scores"];
        let mut display = None;
        let mut cells = Vec::new();
        for partition in ["calibration", "validation", "evaluation", "pooled_oof"] {
            if partition == "pooled_oof" && !data[partition].is_object() {
                continue;
            }
            let part = &data[partition];
            let n = part["n"].as_u64().unwrap_or(0);
            let used = if data["custom_selection"] == true {
                "unknown"
            } else if partition == "calibration" {
                "training"
            } else if data[format!("{partition}_used_for_selection")] == true {
                "yes"
            } else {
                "no"
            };
            let mut cell = "—".to_string();
            if let Some(raw) = part["raw"].as_object() {
                for (metric, value) in raw {
                    scores.serialize((
                        g["rule"].as_u64(),
                        text("path"),
                        text("group"),
                        text("metric"),
                        text("method"),
                        partition,
                        n,
                        metric,
                        value.as_f64(),
                        used,
                        "",
                    ))?;
                }
                if let Some(key) = ["AUCroc", "RMSE", "Accuracy"]
                    .into_iter()
                    .find(|key| raw.contains_key(*key))
                {
                    display = Some(key);
                    cell = format!(
                        "{} (n={n}){}",
                        valtext(&raw[key]),
                        match used {
                            "yes" => " · 参与筛选",
                            "unknown" => " · 自定义",
                            _ => "",
                        }
                    );
                }
            } else {
                let reason = part["reason"]
                    .as_str()
                    .or_else(|| g["reason"].as_str())
                    .unwrap_or("not_available");
                scores.serialize((
                    g["rule"].as_u64(),
                    text("path"),
                    text("group"),
                    text("metric"),
                    text("method"),
                    partition,
                    n,
                    "",
                    "",
                    used,
                    reason,
                ))?;
            }
            if matches!(partition, "validation" | "evaluation") {
                cells.push(cell);
            }
        }
        let threshold = valtext(&g["threshold"]);
        let included = g["member_count"].as_u64().unwrap_or(0);
        let effective = g["effective_members"].as_u64().unwrap_or(included);
        let _=write!(html,"<tr><td>{}</td><td>{} · {} {threshold}</td><td>{}</td><td>{}</td><td>{effective} / {included}</td><td>{}</td><td>{}</td><td>{}</td><td>{detail}</td></tr>",g["rule"],text("metric"),text("mode"),text("method"),text("group"),display.unwrap_or("—"),cells[0],cells[1]);
    }
    html.push_str("</table></div></section>");
    scores.flush()?;
    group_diagnostics::index(dir, groups, &mut html)?;
    fs::write(dir.join("index.html"), html)?;
    fs::write(
        dir.join("index.json"),
        serde_json::to_vec_pretty(
            &json!({"version":1,"active":count,"primary":primary,"groups":groups}),
        )?,
    )?;
    Ok(())
}

pub(super) fn link(root: &Path) -> Result<()> {
    let file = root.join("report.html");
    let html = fs::read_to_string(&file)?;
    let banner = r#"</header><section><a href="ensembles/index.html">查看筛选组的成员、权重与实际评分 →</a><p>本页的折外评分与根目录投影属于基础集成。筛选组单独保存，使用各自的共同样本评分。</p></section>"#;
    fs::write(file, html.replacen("</header>", banner, 1))?;
    let mut md = fs::OpenOptions::new()
        .append(true)
        .open(root.join("report.md"))?;
    writeln!(
        md,
        "\n[筛选集成组的实际成员和评分](ensembles/index.html)。本页汇总基础集成。"
    )?;
    Ok(())
}
