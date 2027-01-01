//! Opt-in diagnostics for one archived ensemble. Never use validation or external rows.
use super::*;
use ensemble_review::Source;
use sdmflow_engine::analysis as stats;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(super) const MAX_ROWS: usize = 100_000;
pub(super) const MAX_SCAN: usize = 500_000;
pub(super) const MAX_CALLS: usize = 5_000_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GroupDiagnostics {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pooled_oof: bool,
    pub variables: Vec<String>,
    pub groups: Vec<String>,
    pub importance_reps: usize,
    pub curve_points: usize,
    pub curve_fixed: String,
}

impl Default for GroupDiagnostics {
    fn default() -> Self {
        Self {
            pooled_oof: false,
            variables: vec![],
            groups: vec![],
            importance_reps: 1,
            curve_points: 100,
            curve_fixed: "mean".into(),
        }
    }
}

pub(super) fn validate(p: &Project) -> Result<()> {
    let Some(opt) = &p.group_diagnostics else {
        return Ok(());
    };
    if opt.importance_reps > 20
        || !(opt.curve_points == 0 || (2..=501).contains(&opt.curve_points))
        || (!opt.pooled_oof && opt.importance_reps + opt.curve_points == 0)
        || !matches!(opt.curve_fixed.as_str(), "mean" | "median" | "min" | "max")
    {
        return Err(
            "SDMFLOW_GROUP_DIAGNOSTICS: 集合置换 0 至 20 次，曲线为 0 或 2 至 501 点，请启用合并留出或至少一项训练诊断"
                .into(),
        );
    }
    for (items, limit) in [(&opt.variables, 24), (&opt.groups, 128)] {
        if items.len() > limit
            || items.iter().any(|s| s.trim().is_empty())
            || items.iter().collect::<HashSet<_>>().len() != items.len()
        {
            return Err("SDMFLOW_GROUP_DIAGNOSTICS: 变量或组名为空、重复或超过限额".into());
        }
    }
    Ok(())
}

#[derive(PartialEq)]
pub(super) struct Sample {
    lon: Option<f64>,
    lat: Option<f64>,
    pub(super) response: f64,
    pub(super) x: Vec<f64>,
}

type Rows = BTreeMap<(u32, Option<usize>), Sample>;

fn number(s: &str) -> Result<f64> {
    s.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "SDMFLOW_GROUP_SAMPLE_VALUE".into())
}

pub(super) fn parse(r: &csv::StringRecord, width: usize) -> Result<Sample> {
    let coord = |s: &str| (!s.is_empty()).then(|| number(s)).transpose();
    Ok(Sample {
        lon: coord(&r[2])?,
        lat: coord(&r[3])?,
        response: number(&r[4])?,
        x: (0..width)
            .map(|j| number(&r[6 + j]))
            .collect::<Result<_>>()?,
    })
}

// Members in a common job share a single sample table. Across jobs, require
// both stable identifiers plus identical coordinates, labels and predictors.
fn common_rows(
    p: &Project,
    sources: &[Source],
    active: &[usize],
    variables: &[String],
    progress: &Progress,
) -> Result<Option<Rows>> {
    let mut partitions = BTreeMap::<&Path, BTreeSet<usize>>::new();
    for &i in active {
        let source = &sources[i];
        let held = partitions.entry(&source.dir).or_default();
        if source.fold != 0 {
            held.insert(source.fold);
        }
    }
    let mut previous = Rows::new();
    let mut scanned = 0;
    for (step, (dir, held)) in partitions.into_iter().enumerate() {
        progress.check()?;
        let mut roles = spatial_cv::ArchiveRoles::open(p, dir, held.iter().copied())?;
        let mut reader = csv::Reader::from_path(dir.join("samples.csv"))?;
        let header = reader.headers()?;
        for (j, v) in variables.iter().enumerate() {
            if header.get(6 + j) != Some(format!("var_{v}").as_str()) {
                return Err("SDMFLOW_SAMPLE_VARIABLE_ORDER".into());
            }
        }
        let mut next = Rows::new();
        for record in reader.records() {
            scanned += 1;
            if scanned > MAX_SCAN {
                return Ok(None);
            }
            if scanned % 128 == 0 {
                progress.check()?
            }
            let r = record?;
            if roles.omitted(&r)? || held.contains(&r[5].parse::<usize>()?) {
                continue;
            }
            let key = (
                r[0].parse()?,
                (!r[1].is_empty()).then(|| r[1].parse()).transpose()?,
            );
            if step > 0 && !previous.contains_key(&key) {
                continue;
            }
            let row = parse(&r, variables.len())?;
            if previous.get(&key).is_some_and(|old| *old != row) || next.insert(key, row).is_some()
            {
                return Err("SDMFLOW_GROUP_SAMPLE_IDENTITY: 样本标识重复或跨任务数据不一致".into());
            }
            if next.len() > MAX_ROWS {
                return Ok(None);
            }
        }
        roles.finish()?;
        previous = next;
        if previous.is_empty() {
            break;
        }
    }
    Ok(Some(previous))
}

struct Prediction<'a> {
    p: &'a Project,
    b: &'a Bundle,
    active: &'a [usize],
    values: Vec<f64>,
    critical: Option<f64>,
}

impl Prediction<'_> {
    fn predict(&mut self, x: &[f64]) -> Result<f64> {
        for &j in self.active {
            self.values[j] = self.b.fits[j].predict(x);
        }
        ensemble_review::aggregate(self.p, self.b, &self.values)
    }

    // These describe the raw contributing members, not uncertainty in a fitted response.
    fn uncertainty(&self, prediction: f64) -> Result<[Option<f64>; 5]> {
        let values: Vec<_> = self.active.iter().map(|&i| self.values[i]).collect();
        if self.p.factor() {
            let hits = values.iter().filter(|&&v| v == prediction).count();
            return Ok([
                Some(hits as f64 / values.len() as f64),
                None,
                None,
                None,
                None,
            ]);
        }
        let unit = vec![1.; values.len()];
        let summary = ensemble::statistics(&values, &unit, &unit, self.critical)?;
        Ok([
            None,
            Some(summary.mean),
            summary.cv,
            summary.lower,
            summary.upper,
        ])
    }

    fn baseline(&mut self, dir: &Path, rows: &Rows, progress: &Progress) -> Result<Vec<f64>> {
        let mut table = csv::Writer::from_path(dir.join("group_training.csv"))?;
        table.write_record([
            "pixel_id",
            "source_row",
            "prediction",
            "mode_frequency",
            "member_mean",
            "member_cv",
            "mean_lower",
            "mean_upper",
        ])?;
        let mut baseline = Vec::with_capacity(rows.len());
        for (&(id, source), r) in rows {
            if baseline.len() % 128 == 0 {
                progress.check()?
            }
            let y = self.predict(&r.x)?;
            table.serialize((id, source, y, self.uncertainty(y)?))?;
            baseline.push(y);
        }
        table.flush()?;
        Ok(baseline)
    }

    fn shuffle_column(
        &mut self,
        rows: &[&Sample],
        j: usize,
        seed: u64,
        progress: &Progress,
    ) -> Result<Vec<f64>> {
        let order = stats::shuffle(rows.len(), seed)?;
        let mut shuffled = Vec::with_capacity(rows.len());
        let mut x = rows[0].x.clone();
        for (i, k) in order.into_iter().enumerate() {
            if i % 128 == 0 {
                progress.check()?
            }
            x.copy_from_slice(&rows[i].x);
            x[j] = rows[k].x[j];
            shuffled.push(self.predict(&x)?);
        }
        Ok(shuffled)
    }

    fn importance(
        &mut self,
        dir: &Path,
        rows: &[&Sample],
        baseline: &[f64],
        cols: &[usize],
        opt: &GroupDiagnostics,
        progress: &Progress,
    ) -> Result<(usize, Value)> {
        if opt.importance_reps == 0 {
            return Ok((0, Value::Null));
        }
        let mut output = csv::Writer::from_path(dir.join("group_importance.csv"))?;
        output.write_record([
            "variable",
            "replicate",
            "seed",
            "method",
            "importance",
            "status",
        ])?;
        let method = if self.p.factor() {
            "spearman"
        } else {
            "pearson"
        };
        let mut summary = json!({});
        let mut undefined = 0;
        for &j in cols {
            let variable = diagnostics::csv_text(&self.b.variables[j]);
            let mut scores = Vec::with_capacity(opt.importance_reps);
            for rep in 1..=opt.importance_reps {
                progress.check()?;
                let seed = self.p.seed.wrapping_add((rep + j + 1) as u64);
                let values = self.shuffle_column(rows, j, seed, progress)?;
                let score = stats::importance(baseline, &values, self.p.factor())?;
                scores.push(score);
                let status = if score.is_some() {
                    "ok"
                } else {
                    undefined += 1;
                    "constant_prediction"
                };
                output.serialize((&variable, rep, seed, method, score, status))?;
            }
            let values = stats::Summary::from_scores(&scores)?;
            summary[&self.b.variables[j]] = json!({"valid":values.count,"missing":values.missing,"mean":values.mean,"sd":values.sd});
        }
        output.flush()?;
        Ok((undefined, summary))
    }
}

// Use only common training values, including for the support of each response curve.
fn axis(mut values: Vec<f64>, categorical: bool, opt: &GroupDiagnostics) -> (f64, Vec<f64>) {
    values.sort_by(f64::total_cmp);
    let lo = values[0];
    let hi = values[values.len() - 1];
    if categorical {
        let mode = values
            .chunk_by(|a, b| a == b)
            .rev()
            .max_by_key(|group| group.len())
            .unwrap()[0];
        values.dedup();
        return (mode, values);
    }
    let fixed = match opt.curve_fixed.as_str() {
        "min" => lo,
        "max" => hi,
        "median" => evaluation::quantile(&values, 0.5),
        _ => values.iter().sum::<f64>() / values.len() as f64,
    };
    if lo == hi {
        return (fixed, vec![lo]);
    }
    let last = opt.curve_points - 1;
    let grid = (0..=last)
        .map(|i| {
            if i == last {
                hi
            } else {
                lo + (hi - lo) * (i as f64 / last as f64)
            }
        })
        .collect();
    (fixed, grid)
}

impl Prediction<'_> {
    fn curves(
        &mut self,
        dir: &Path,
        rows: &[&Sample],
        cols: &[usize],
        opt: &GroupDiagnostics,
        progress: &Progress,
    ) -> Result<Value> {
        if opt.curve_points == 0 {
            return Ok(Value::Null);
        }
        let mut table = csv::Writer::from_path(dir.join("group_curves.csv"))?;
        table.write_record([
            "variable",
            "value",
            "prediction",
            "mode_frequency",
            "member_mean",
            "member_cv",
            "mean_lower",
            "mean_upper",
        ])?;
        let mut axes = Vec::new();
        let mut fixed = Vec::new();
        for (j, name) in self.b.variables.iter().enumerate() {
            progress.check()?;
            let values = rows.iter().map(|r| r.x[j]).collect();
            let (point, grid) = axis(values, self.p.categorical.contains(name), opt);
            axes.push(grid);
            fixed.push(point);
        }
        let mut x = fixed.clone();
        for &j in cols {
            let name = diagnostics::csv_text(&self.b.variables[j]);
            for &value in &axes[j] {
                progress.check()?;
                x[j] = value;
                let y = self.predict(&x)?;
                table.serialize((&name, value, y, self.uncertainty(y)?))?;
            }
            x[j] = fixed[j];
        }
        table.flush()?;
        Ok(json!(self
            .b
            .variables
            .iter()
            .zip(fixed)
            .collect::<BTreeMap<_, _>>()))
    }

    fn evaluate(
        &mut self,
        dir: &Path,
        sources: &[Source],
        opt: &GroupDiagnostics,
        progress: &Progress,
    ) -> Result<Value> {
        let bundle = self.b;
        let names = &bundle.variables;
        let cols = if opt.variables.is_empty() {
            (0..names.len()).collect()
        } else {
            opt.variables
                .iter()
                .map(|name| {
                    names.iter().position(|v| v == name).ok_or_else(|| {
                        format!("SDMFLOW_GROUP_DIAGNOSTICS_VARIABLE: 缺少变量 {name}")
                    })
                })
                .collect::<std::result::Result<Vec<_>, _>>()?
        };
        if opt.importance_reps == 0 && opt.curve_points == 0 {
            return Ok(json!({"status":"skipped","reason":"pooled_only"}));
        }
        let Some(data) = common_rows(self.p, sources, self.active, names, progress)? else {
            return Ok(json!({"status":"skipped","reason":"sample_limit"}));
        };
        let n = data.len();
        if n == 0 {
            return Ok(json!({"status":"skipped","reason":"no_common_training_rows","n":0}));
        }
        let points = if opt.curve_points == 0 {
            0
        } else {
            opt.curve_points.max(32)
        };
        let cost = self.active.len() as u64
            * (n as u64
                + cols.len() as u64 * (n as u64 * opt.importance_reps as u64 + points as u64));
        if cost > MAX_CALLS as u64 {
            return Ok(
                json!({"status":"skipped","reason":"prediction_limit","estimated_calls":cost,"n":n}),
            );
        }
        progress.step("按集合成员的共同训练样本计算诊断")?;
        let reference = self.baseline(dir, &data, progress)?;
        let rows: Vec<_> = data.values().collect();
        let (undefined, summary) = self.importance(dir, &rows, &reference, &cols, opt, progress)?;
        let fixed = self.curves(dir, &rows, &cols, opt, progress)?;
        Ok(json!({
            "status":"complete","n":n,"estimated_calls":cost,
            "variables":cols.iter().map(|&i|&names[i]).collect::<Vec<_>>(),
            "fixed_values":fixed, "undefined_importance":undefined, "importance_summary":summary,
            "importance_reps":opt.importance_reps,"curve_points":opt.curve_points,
            "seed":self.p.seed,"alpha":self.p.alpha,"curve_fixed":opt.curve_fixed,
            "prediction":if self.p.factor(){"mode"}else{"ensemble"},
            "importance_method":if self.p.factor(){"spearman"}else{"pearson"},
            "uncertainty":if self.p.factor(){"mode_frequency"}else{"unweighted_member_cv_and_mean_t_interval"},
        }))
    }
}

pub(super) fn write(
    dir: &Path,
    p: &Project,
    b: &Bundle,
    sources: &[Source],
    active: &[usize],
    selection: &Value,
    progress: &Progress,
) -> Result<Option<Value>> {
    let Some(opt) = &p.group_diagnostics else {
        return Ok(None);
    };
    let key = selection["group"].as_str().ok_or("SDMFLOW_BAD_GROUP")?;
    if !opt.groups.is_empty() && !opt.groups.iter().any(|g| g == key) {
        return Ok(None);
    }
    let mut pred = Prediction {
        p,
        b,
        active,
        values: vec![0.; b.fits.len()],
        critical: ensemble::critical(active.len(), p.alpha)?,
    };
    let mut info = pred.evaluate(dir, sources, opt, progress)?;
    info["group"] = json!(key);
    info["method"] = json!(p.ensemble);
    info["partition"] = json!("common_training");
    info["member_ids"] = json!(active
        .iter()
        .map(|&i| selection["member_ids"][i].as_str().unwrap_or(&b.names[i]))
        .collect::<Vec<_>>());
    info["limits"] =
        json!({"max_rows":MAX_ROWS,"max_scan":MAX_SCAN,"max_member_predictions":MAX_CALLS});
    fs::write(
        dir.join("group_diagnostics.json"),
        serde_json::to_vec_pretty(&info)?,
    )?;
    Ok(Some(info))
}

pub(super) fn section(html: &mut String, info: &Value) {
    html.push_str(r#"<section><h2>集合模型诊断</h2><p><a href="group_diagnostics.json">计算口径与有效成员</a></p>"#);
    if info["status"] == "complete" {
        let _ = write!(
            html,
            r#"<p>仅使用实际贡献成员的 <a href="group_training.csv">{} 条共同训练记录</a>，不含留出或外部评估行。仅供模型解释。</p>"#,
            info["n"]
        );
        if info["importance_reps"].as_u64().unwrap_or(0) > 0 {
            html.push_str(r#"<p><a href="group_importance.csv">逐次置换重要性</a>。常量预测的相关性无定义，分值留空。</p>"#);
        }
        if info["curve_points"].as_u64().unwrap_or(0) > 0 {
            html.push_str(r#"<p><a href="group_curves.csv">单变量响应曲线</a>。分类保留众数和众数频率，数值型变异系数按比值记录，区间描述等权成员均值，不表示预测区间。</p>"#);
        }
    } else {
        html.push_str(match info["reason"].as_str() {
            Some("pooled_only") => "<p>只请求了合并留出评分。</p>",
            Some("no_common_training_rows") => "<p>没有共同训练行，已跳过集合诊断。</p>",
            Some("sample_limit") => "<p>样本扫描量超限，请缩小成员范围。</p>",
            _ => "<p>预计计算量超限，请减少变量、成员、置换次数或曲线点数。</p>",
        });
    }
    html.push_str("</section>");
}

pub(super) fn index(dir: &Path, groups: &[Value], html: &mut String) -> Result<()> {
    let mut requested = groups
        .iter()
        .filter(|g| g["scores"]["group_diagnostics"].is_object())
        .peekable();
    if requested.peek().is_none() {
        return Ok(());
    }
    let mut output = csv::Writer::from_path(dir.join("diagnostics.csv"))?;
    output.write_record([
        "rule",
        "group",
        "path",
        "method",
        "status",
        "reason",
        "n",
        "variable",
        "valid",
        "missing",
        "mean_importance",
        "sd",
    ])?;
    for group in requested {
        let result = &group["scores"]["group_diagnostics"];
        let mut row = |name: &str, s: &Value| {
            output.serialize((
                group["rule"].as_u64(),
                group["group"].as_str(),
                group["path"].as_str(),
                group["method"].as_str(),
                result["status"].as_str(),
                result["reason"].as_str(),
                result["n"].as_u64(),
                diagnostics::csv_text(name),
                s["valid"].as_u64(),
                s["missing"].as_u64(),
                s["mean"].as_f64(),
                s["sd"].as_f64(),
            ))
        };
        if let Some(summary) = result["importance_summary"].as_object() {
            for (name, s) in summary {
                row(name, s)?;
            }
        } else {
            row("", &Value::Null)?;
        }
    }
    output.flush()?;
    html.push_str(r#"<section><a href="diagnostics.csv">集合诊断与变量重要性比较</a><p>各组依据本组贡献成员的共同训练记录计算，请先核对样本范围。</p></section>"#);
    Ok(())
}
