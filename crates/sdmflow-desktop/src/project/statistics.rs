//! Grouping and reporting consume immutable fitted results. Nothing computed
//! here feeds back into fitting, ensemble selection or cutoff optimization.
use super::figures::esc;
use super::*;
use sdmflow_engine::analysis::{self as stats, Summary as Distribution};
use std::fmt::Write as _;

pub(super) fn permutation(
    p: &Project,
    algo: &str,
    names: &[String],
    fit: &Fitted,
    rows: &[Record],
    baseline: &[f64],
    progress: &Progress,
) -> Result<Vec<Option<f64>>> {
    if p.importance_reps == 0 {
        return Ok(Vec::new());
    }
    let mut x = rows.first().ok_or("SDMFLOW_NO_OBSERVATIONS")?.x.clone();
    let mut values = vec![0.; rows.len()];
    let mut results = Vec::with_capacity(x.len() * p.importance_reps);
    if names.len() != x.len() {
        return Err("SDMFLOW_IMPORTANCE_COUNT".into());
    }
    for (col, var) in names.iter().enumerate() {
        if !p.permute(algo, var) {
            results.resize(results.len() + p.importance_reps, None);
            continue;
        }
        for rep in 1..=p.importance_reps {
            progress.check()?;
            let seed = p.seed.wrapping_add((rep + col + 1) as u64);
            let order = stats::shuffle(rows.len(), seed)?;
            for (i, &idx) in order.iter().enumerate() {
                if i % 128 == 0 {
                    progress.check()?;
                }
                x.copy_from_slice(&rows[i].x);
                x[col] = rows[idx].x[col];
                values[i] = fit.predict(&x);
            }
            results.push(stats::importance(baseline, &values, p.factor())?);
        }
    }
    Ok(results)
}

struct Group {
    model: String,
    run: String,
    pa: String,
    cv: String,
    full: String,
}

impl Group {
    fn new(p: &Project, species: &str, algo: &str, run: &str) -> Self {
        let pa = if p.response == "presence" {
            format!("PA{}", p.pa_column)
        } else {
            "allData".to_owned()
        };
        let cv = format!("CV{}", p.cv_column);
        let repeat = if p.cv_series_length.unwrap_or(1) > 1 || p.cv_column > 1 {
            format!("_{cv}")
        } else {
            String::new()
        };
        let full = diagnostics::csv_text(&format!("{species}_{pa}{repeat}_{run}_{algo}"));
        Self {
            model: algo.into(),
            run: run.into(),
            pa,
            cv,
            full,
        }
    }
    fn scope(&self) -> &'static str {
        if self.run == "allRun" {
            "full"
        } else {
            "folds"
        }
    }
}

pub(super) fn write_single(
    root: &Path,
    p: &Project,
    species: &str,
    trained: &Trained,
    progress: &Progress,
) -> Result<()> {
    let mut full = csv::Writer::from_path(root.join("importance.csv"))?;
    full.write_record(["model", "variable", "replicate", "one_minus_correlation"])?;
    let mut perm = writer(root, "permutation.csv", &PERM)?;
    let mut scores = writer(root, "group_scores.csv", &SCORES)?;
    if trained.members.len() != trained.importances.len() {
        return Err("SDMFLOW_IMPORTANCE_COUNT".into());
    }
    for (member, values) in trained.members.iter().zip(&trained.importances) {
        progress.check()?;
        let algo = &member.algo;
        let run = if member.fold == 0 {
            "allRun".into()
        } else {
            format!("RUN{}", member.fold)
        };
        let g = Group::new(p, species, algo, &run);
        let detail = if member.fold == 0 {
            &trained.report[algo]
        } else {
            &trained.report[algo]["folds"][member.fold - 1]
        };
        for dataset in ["calibration", "validation", "evaluation"] {
            let Some(raw) = detail[dataset]["raw"].as_object() else {
                continue;
            };
            let mut emit = |metric: &str, scale: &str, value: Option<f64>| -> Result<()> {
                scores.serialize((
                    &g.full, algo, &run, &g.pa, &g.cv, dataset, metric, scale, value,
                ))?;
                Ok(())
            };
            for (metric, value) in raw {
                emit(metric, "raw", value.as_f64())?;
                if p.binary() {
                    if let Some(key) = match metric.as_str() {
                        "TSS" => Some("tss"),
                        "AUCroc" => Some("auc"),
                        _ => None,
                    } {
                        emit(
                            metric,
                            "selection",
                            detail["selection"][key][dataset].as_f64(),
                        )?;
                    }
                }
            }
        }
        if values.len() != trained.bundle.variables.len() * p.importance_reps {
            return Err("SDMFLOW_IMPORTANCE_COUNT".into());
        }
        for (col, var) in trained.bundle.variables.iter().enumerate() {
            if !p.permute(algo, var) {
                continue;
            }
            let var = diagnostics::csv_text(var);
            for rep in 1..=p.importance_reps {
                let score = values[col * p.importance_reps + rep - 1];
                let seed = p.seed.wrapping_add((rep + col + 1) as u64);
                let method = if p.factor() { "spearman" } else { "pearson" };
                let status = if score.is_some() {
                    "ok"
                } else {
                    "constant_prediction"
                };
                perm.serialize((
                    &g.full, algo, &run, &g.pa, &g.cv, &var, rep, seed, method, score, status,
                ))?;
                if member.fold == 0 {
                    full.serialize((algo, &var, rep, score))?;
                }
            }
        }
    }
    full.flush()?;
    perm.flush()?;
    scores.flush()?;
    drop((full, perm, scores));
    summarize(root, p, progress)
}

const PERM: [&str; 11] = [
    "full_name",
    "model",
    "run",
    "pa",
    "cv",
    "variable",
    "replicate",
    "seed",
    "method",
    "importance",
    "status",
];
const SCORES: [&str; 9] = [
    "full_name",
    "model",
    "run",
    "pa",
    "cv",
    "partition",
    "metric",
    "scale",
    "value",
];

fn writer(root: &Path, file: &str, fields: &[&str]) -> Result<csv::Writer<File>> {
    let mut output = csv::Writer::from_path(root.join(file))?;
    output.write_record(fields)?;
    Ok(output)
}

pub(super) fn write_batch(
    root: &Path,
    p: &Project,
    index: &[serde_json::Value],
    progress: &Progress,
) -> Result<()> {
    for (name, fields) in [
        ("permutation.csv", &PERM[..]),
        ("group_scores.csv", &SCORES[..]),
    ] {
        let mut output = writer(root, name, fields)?;
        for item in index {
            let dir = item["directory"].as_str().ok_or("SDMFLOW_BAD_RUNS")?;
            let sub = root.join(dir).join(name);
            let mut input = csv::Reader::from_path(sub)?;
            if input.headers()?.iter().ne(fields.iter().copied()) {
                return Err("SDMFLOW_SUMMARY_HEADER".into());
            }
            for (i, r) in input.records().enumerate() {
                if i % 512 == 0 {
                    progress.check()?;
                }
                output.write_record(&r?)?;
            }
        }
        output.flush()?;
    }
    summarize(root, p, progress)
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
struct Key {
    scope: &'static str,
    by: &'static str,
    group: String,
    dataset: String,
    metric: String,
    scale: String,
}

mod aggregate;
type Groups = BTreeMap<Key, Distribution>;

pub fn export_metric_guide(response: &str, path: &Path) -> Result<()> {
    let metrics = stats::metrics(response)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut out = csv::Writer::from_writer(&mut temp);
        out.write_record(["metric", "title", "target", "interpretation"])?;
        for item in metrics {
            out.serialize((item.key, item.title, item.target, item.interpretation))?;
        }
        out.flush()?;
    }
    temp.persist_noclobber(path)?;
    Ok(())
}

fn guide(root: &Path, p: &Project, html: &mut String) -> Result<()> {
    export_metric_guide(&p.response, &root.join("metric_guide.csv"))?;
    html.push_str("<details><summary>指标解释与参考目标</summary><p>目标值描述指标的理想方向。它与分类阈值、筛选阈值含义不同。未定义的分数留空，不参与均值和标准差的计算。</p><table><tr><th>指标</th><th>中文名称</th><th>目标值</th><th>判读</th></tr>");
    for item in stats::metrics(&p.response)? {
        let _ = write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            item.key, item.title, item.target, item.interpretation
        );
    }
    html.push_str("</table></details>");
    Ok(())
}

fn summarize(root: &Path, p: &Project, progress: &Progress) -> Result<()> {
    progress.step("汇总各折、背景组与置换分数")?;
    let mut html = String::from(
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline'"><title>Sdmflow · 分组统计</title>"#,
    );
    html.push_str("<style>");
    html.push_str(figures::CSS);
    html.push_str(r#"</style><header><b>SDMFLOW &nbsp; / &nbsp; MODEL ANALYSIS</b><h1>分组统计与变量重要性</h1><p>每个分数代表一次拟合。各折和各次重复可共用观测，标准差只描述离散程度。</p></header><section><a href="report.html">返回报告</a>　<a href="group_scores.csv">逐项分数</a>　<a href="evaluation_summary.csv">分组统计表</a>　<a href="metric_guide.csv">指标表</a></section>"#);
    guide(root, p, &mut html)?;
    {
        let values = aggregate::summarize_table(root, false, progress)?;
        charts(&values, p, &mut html)?;
    }
    {
        let values = aggregate::summarize_table(root, true, progress)?;
        importance_charts(&values, &mut html);
    }
    html.push_str("</html>");
    fs::write(root.join("statistics.html"), html)?;
    Ok(())
}

fn comparison(data: &[(String, Distribution, Distribution)], a: &str, b: &str) -> String {
    if data.is_empty() {
        return "<small>没有同时定义这两个指标的拟合。</small>".into();
    }
    let extent = |axis: bool| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for (_, x, y) in data {
            let s = if axis { x } else { y };
            let m = s.mean.unwrap();
            lo = lo.min(m - s.sd.unwrap_or(0.));
            hi = hi.max(m + s.sd.unwrap_or(0.));
        }
        let pad = if hi == lo {
            (0.05 * hi.abs()).max(0.01)
        } else {
            (hi - lo) * 0.1
        };
        (lo - pad, hi + pad)
    };
    let (x0, x1) = extent(true);
    let (y0, y1) = extent(false);
    let x = |v: f64| 72. + (v - x0) / (x1 - x0) * 520.;
    let y = |v: f64| 300. - (v - y0) / (y1 - y0) * 265.;
    let mut svg = format!(
        r#"<svg viewBox="0 0 630 354" role="img" aria-label="{a} 与 {b} 的均值及样本标准差"><text x="8" y="16">{b}</text><text x="330" y="350" text-anchor="middle">{a}</text>"#
    );
    for i in 0..=4 {
        let fraction = i as f64 * 0.25;
        let v = x0 + (x1 - x0) * fraction;
        let w = y0 + (y1 - y0) * fraction;
        let (xx, yy) = (x(v), y(w));
        let _ = write!(
            svg,
            r##"<path d="M{xx:.2} 35 V300 M72 {yy:.2} H592" stroke="#dce7e5" fill="none"/><text x="{xx:.2}" y="321" text-anchor="middle">{v:.3}</text><text x="63" y="{yy:.2}" dy="4" text-anchor="end">{w:.3}</text>"##
        );
    }
    let mut table=format!("<table><tr><th>组</th><th>{a} 均值</th><th>标准差</th><th>{b} 均值</th><th>标准差</th></tr>");
    let fmt = |v: Option<f64>| v.map_or("—".to_string(), |x| format!("{x:.5}"));
    for (i, (name, left, right)) in data.iter().enumerate() {
        let label = esc(name);
        let (u, v) = (left.mean.unwrap(), right.mean.unwrap());
        let (xx, yy) = (x(u), y(v));
        let dx = x(u + left.sd.unwrap_or(0.)) - xx;
        let dy = yy - y(v + right.sd.unwrap_or(0.));
        let color = ["#007568", "#c35c2d", "#4d56ae", "#955577", "#7b701e"][i % 5];
        let _ = write!(
            svg,
            r#"<g transform="translate({xx:.2} {yy:.2})"><title>{label} · {a} {u:.6} · {b} {v:.6}</title><path stroke="{color}" stroke-width="1.6" d="M-{dx:.2} 0 H{dx:.2} M0 -{dy:.2} V{dy:.2}"/><circle r="4.7" fill="{color}" stroke="white"/>"#
        );
        if data.len() <= 10 {
            let (offset, anchor) = if xx > 490. { (-7, "end") } else { (7, "start") };
            let _ = write!(
                svg,
                r#"<text x="{offset}" y="-7" text-anchor="{anchor}">{label}</text>"#
            );
        }
        svg.push_str("</g>");
        let _ = write!(
            table,
            "<tr><td>{label}</td><td>{u:.5}</td><td>{}</td><td>{v:.5}</td><td>{}</td></tr>",
            fmt(left.sd),
            fmt(right.sd)
        );
    }
    format!(
        "<div class=grid><figure>{svg}</svg></figure><div class=scroll>{table}</table></div></div>"
    )
}

fn charts(groups: &Groups, p: &Project, doc: &mut String) -> Result<()> {
    let (first, second) = p.keys();
    let scale = if p.binary() { "selection" } else { "raw" };
    doc.push_str("<section><h2>模型表现</h2><p>点表示组内均值，横线和竖线表示正负一个样本标准差。只有一项有效值时不计算标准差。图中标记可悬停查看数值。</p>");
    if p.binary() {
        doc.push_str("<p>双指标图使用模型筛选分数。训练集选择的 TSS 阈值用于该折验证集和独立评估集。下方各指标箱线图使用原始评分，二者可能不同。</p>");
    }
    doc.push_str("<small>各折和全数据拟合分开展示。下载表中 scope=all 额外汇总两类拟合，便于与参考表复核。</small></section>");
    for (dataset, scope, title) in [
        ("validation", "folds", "验证折"),
        ("calibration", "folds", "各折训练集"),
        ("calibration", "full", "全数据拟合"),
        ("evaluation", "folds", "独立评估集 · 折模型"),
        ("evaluation", "full", "独立评估集 · 全数据模型"),
    ] {
        let mut section = String::new();
        for (axis, axis_label) in [
            ("algo", "算法"),
            ("PA", "背景组"),
            ("cv", "验证重复"),
            ("run", "折号"),
        ] {
            if axis == "run" && scope == "full" {
                continue;
            }
            let selected = groups
                .iter()
                .filter(|(key, _)| {
                    key.by == axis
                        && key.dataset == dataset
                        && if axis == "run" {
                            key.scope == "all" && key.group != "allRun"
                        } else {
                            key.scope == scope
                        }
                })
                .collect::<Vec<_>>();
            let n = selected
                .iter()
                .map(|(k, _)| &k.group)
                .collect::<HashSet<_>>()
                .len();
            if n == 0 || (axis != "algo" && n < 2) {
                continue;
            }
            let mut paired = Vec::new();
            for (key, items) in &selected {
                if key.metric != first || key.scale != scale {
                    continue;
                }
                let mut other = (*key).clone();
                other.metric = second.into();
                if let Some(v) = groups.get(&other) {
                    let a = (*items).clone();
                    let b = v.clone();
                    if a.count > 0 && b.count > 0 {
                        paired.push((key.group.clone(), a, b));
                    }
                }
            }
            let _ = write!(
                section,
                "<details{}><summary>按{axis_label}分组 · {n} 组</summary>{}",
                if axis == "algo" { " open" } else { "" },
                comparison(&paired, first, second)
            );
            section.push_str("<details><summary>逐指标分布</summary><p>箱体表示四分位区间，线段表示全距，橙点表示均值。</p><div class=grid>");
            for m in stats::metrics(&p.response)? {
                let plot = selected
                    .iter()
                    .filter(|(k, _)| k.metric == m.key && k.scale == "raw")
                    .map(|(k, v)| (k.group.clone(), (*v).clone()))
                    .collect::<Vec<_>>();
                if plot.iter().all(|(_, v)| v.count == 0) {
                    continue;
                }
                let _ = write!(
                    section,
                    "<figure><figcaption>{} · {}</figcaption>{}</figure>",
                    m.key,
                    m.title,
                    figures::box_summary(&plot)
                );
            }
            section.push_str("</div></details></details>");
        }
        if !section.is_empty() {
            let _ = write!(
                doc,
                "<details{}><summary>{title}</summary>{section}</details>",
                if dataset == "validation" { " open" } else { "" }
            );
        }
    }
    Ok(())
}

fn importance_charts(groups: &Groups, doc: &mut String) {
    doc.push_str(r#"<section><h2>置换变量重要性</h2><p><a href="permutation.csv">逐次置换</a>　<a href="importance_summary.csv">分组统计表</a></p>"#);
    if groups.is_empty() {
        doc.push_str("<p>本工程未请求置换。可在主页设置置换次数。</p></section>");
        return;
    }
    doc.push_str("<small>在参与建模的全部记录上置换一个变量，比较原始预测和新预测。多分类与有序分类使用 Spearman 秩相关，其余使用 Pearson 相关。相关系数先保留六位小数，负值按零处理，重要性为 1 减该值。常量预测不计算相关性。分数不用于模型筛选。</small>");
    for (scope, label) in [("folds", "折模型"), ("full", "全数据模型")] {
        for (axis, title) in [
            ("algo", "算法"),
            ("PA", "背景组"),
            ("cv", "验证重复"),
            ("run", "折号"),
        ] {
            if axis == "run" && scope == "full" {
                continue;
            }
            let mut plots = BTreeMap::<String, Vec<(String, Distribution)>>::new();
            for (k, items) in groups {
                if k.by != axis
                    || !(if axis == "run" {
                        k.scope == "all" && k.group != "allRun"
                    } else {
                        k.scope == scope
                    })
                {
                    continue;
                }
                plots
                    .entry(k.group.clone())
                    .or_default()
                    .push((k.metric.clone(), items.clone()));
            }
            if plots.is_empty() || axis != "algo" && plots.len() < 2 {
                continue;
            }
            let _ = write!(
                doc,
                "<details><summary>{label} · 按{title}分组</summary><div class=grid>"
            );
            for (group, items) in plots {
                let _ = write!(
                    doc,
                    "<figure><figcaption>{}</figcaption>{}</figure>",
                    esc(&group),
                    figures::box_summary(&items)
                );
            }
            doc.push_str("</div></details>");
        }
    }
    doc.push_str("</section>");
}
