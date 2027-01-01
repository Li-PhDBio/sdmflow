use super::{fs, Path, Project, Record, Result, Trained};
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(super) const CSS: &str = r##"
body{font:16px/1.6 "Microsoft YaHei UI","Segoe UI",sans-serif;color:#182e35;margin:0 auto;max-width:1160px;background:#f6f6f0;padding:34px}
header{background:#17343d;color:#f5f4eb;padding:26px 32px;border-top:6px solid #ddb165}
header b{color:#afdfcd;letter-spacing:.12em}
h1{font-size:29px;margin:.35em 0}h2{font-size:21px}p{max-width:78ch}
section,details{background:white;padding:18px 24px;margin:18px 0;break-inside:avoid}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,320px),1fr));gap:16px 25px}
summary{cursor:pointer;font-size:18px;font-weight:bold;color:#146258}
table{border-collapse:collapse;font-variant-numeric:tabular-nums;width:100%}
th,td{text-align:right;border-bottom:1px solid #dae2df;padding:.45em}
td:first-child,th:first-child{text-align:left}
svg{width:100%;height:auto;display:block;font:12px "Segoe UI",sans-serif;fill:#445861}
a{color:#105d57}.scroll{overflow:auto}a:focus-visible{outline:2px solid #146258;outline-offset:3px}
small{color:#52686b}figure{margin:0}figcaption{color:#135d5a;font-weight:600}
html{color-scheme:light dark;scrollbar-width:thin;scrollbar-color:#879a99 transparent}
body{background:#f7f8fa;color:#18242d;overflow-wrap:anywhere}
header{background:#143c3c;border-top:none;border-radius:18px}
section,details{border-radius:14px;min-width:0}
.bad{color:#aa3d25}
table{background:inherit}
.grid>*{min-width:0}
.scroll,section,details,body>table{overflow:auto;max-width:100%;scrollbar-width:thin;scrollbar-color:#94a5a5 transparent}
body>table{display:block;margin:16px 0;background:white;border-radius:12px}
body>table>tbody{display:table;width:100%}
td,th{word-break:normal;overflow-wrap:normal}
a:focus-visible,summary:focus-visible{outline:2px solid currentColor;outline-offset:2px}
@media(max-width:640px){body{padding:12px}section,details,header{padding:14px}h1{font-size:23px}h2{font-size:19px}td,th{padding:.4em}}
@media screen and (prefers-color-scheme: dark){
html,.scroll,section,details,body>table{scrollbar-color:#869594 transparent}
body{background:#191e22;color:#f0f3f4}
section,details,body>table{background:#22282d}
a,summary,figcaption{color:#83d9c6}small{color:#b7c5ce}
.bad{color:#ffafa1}th,td{border-color:#414d54}
svg{fill:#e0ebed}svg text{fill:#e0ebed}
svg path[stroke="#15685f"],svg polyline[stroke="#14796f"]{stroke:#58b8a0}
svg circle[fill="#197669"]{fill:#73dbc1}
}
@media print{html{color-scheme:light}body{background:white;padding:0}body>table{display:table}body>table>tbody{display:table-row-group}.scroll,section,details,body>table{overflow:visible}details>summary{list-style:none}details:not([open])>*{display:block}}
"##;
pub(super) fn esc(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn fmt(x: &serde_json::Value) -> String {
    x.as_f64()
        .map(|v| format!("{v:.4}"))
        .unwrap_or_else(|| "NA".into())
}
pub(super) fn boxplot(groups: &[(String, Vec<f64>)]) -> String {
    let items = groups
        .iter()
        .filter_map(|(name, values)| {
            let series = values.iter().copied().map(Some).collect::<Vec<_>>();
            sdmflow_engine::analysis::Summary::from_scores(&series)
                .ok()
                .map(|s| (name.clone(), s))
        })
        .collect::<Vec<_>>();
    box_summary(&items)
}

pub(super) fn box_summary(groups: &[(String, sdmflow_engine::analysis::Summary)]) -> String {
    let width = 560;
    let h = groups.len() * 32 + 42;
    let min = groups
        .iter()
        .filter_map(|g| g.1.min)
        .fold(f64::INFINITY, f64::min);
    let max = groups
        .iter()
        .filter_map(|g| g.1.max)
        .fold(f64::NEG_INFINITY, f64::max);
    if !min.is_finite() {
        return "<small>无有效记录</small>".into();
    }
    let x = |v: f64| {
        if max == min {
            300.
        } else {
            120. + 370. * (v - min) / (max - min)
        }
    };
    let mut s = format!(r#"<svg viewBox="0 0 {width} {h}" role="img">"#);
    for (idx, (name, v)) in groups.iter().enumerate() {
        let y = idx * 32 + 18;
        let short = name.chars().take(13).collect::<String>();
        let _ = write!(
            s,
            r#"<text x="1" y="{}"><title>{}</title>{}</text>"#,
            y + 4,
            esc(name),
            esc(&short)
        );
        let (Some(low), Some(high), Some(q1), Some(q3), Some(median), Some(mean)) =
            (v.min, v.max, v.q25, v.q75, v.median, v.mean)
        else {
            let _ = write!(s, r#"<text x="120" y="{}">无有效值</text>"#, y + 4);
            continue;
        };
        let (l, r, a, b, m) = (x(low), x(high), x(q1), x(q3), x(median));
        let _ = write!(
            s,
            r##"<path stroke="#709b94" d="M{l:.2} {y} H{r:.2}"/><rect x="{a:.2}" y="{}" width="{:.2}" height="16" fill="#c8e6dc"/><path stroke="#15685f" stroke-width="2" d="M{m:.2} {}v16"/><circle r="4" cx="{:.2}" cy="{y}" fill="#bf6a27"><title>{mean:.5}</title></circle><text x="499" y="{}">{mean:.4}</text>"##,
            y - 8,
            (b - a).max(1.),
            y - 8,
            x(mean),
            y + 4
        );
    }
    let _ = write!(
        s,
        r#"<text x="112" y="{}">{min:.3}</text><text x="478" y="{}">{max:.3}</text></svg>"#,
        h - 7,
        h - 7
    );
    s
}
pub(super) fn line(points: &[(f64, f64)], dots: bool) -> String {
    let mut minx = f64::INFINITY;
    let mut miny = minx;
    let mut maxx = f64::NEG_INFINITY;
    let mut maxy = maxx;
    for &(x, y) in points {
        minx = minx.min(x);
        maxx = maxx.max(x);
        miny = miny.min(y);
        maxy = maxy.max(y);
    }
    if !minx.is_finite() {
        return "<small>无有效记录</small>".into();
    }
    let project = |(x, y): (f64, f64)| {
        (
            58. + 312. * (x - minx) / (maxx - minx).max(1e-15),
            155. - 132. * (y - miny) / (maxy - miny).max(1e-15),
        )
    };
    let mut s = format!(
        r##"<svg viewBox="0 0 416 195"><path d="M58 18V155H374" fill="none" stroke="#7b918d"/><text x="0" y="25">{maxy:.3}</text><text x="0" y="153">{miny:.3}</text><text x="55" y="177">{minx:.3}</text><text text-anchor="end" x="385" y="177">{maxx:.3}</text>"##
    );
    if dots {
        for &pair in points.iter().step_by(points.len().div_ceil(450).max(1)) {
            let (x, y) = project(pair);
            let _ = write!(
                s,
                r##"<circle cx="{x:.2}" cy="{y:.2}" r="1.8" fill="#197669" opacity=".42"/>"##
            );
        }
    } else {
        s.push_str(r##"<polyline fill="none" stroke="#14796f" stroke-width="2.4" points=""##);
        for &pair in points {
            let (x, y) = project(pair);
            let _ = write!(s, "{x:.2},{y:.2} ");
        }
        s.push_str("\"/>");
    }
    s.push_str("</svg>");
    s
}

pub(super) fn write_all(
    p: &Project,
    root: &Path,
    rows: &[Record],
    fit: &Trained,
    odmap: &str,
) -> Result<()> {
    let names = &fit.bundle.names;
    let mut doc = format!(
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline'"><title>Sdmflow 本地结果</title><style>{CSS}</style><header><b>SDMFLOW &nbsp; / &nbsp; MODEL RESULTS</b><h1>物种分布建模结果</h1><p>{} 条记录　{} 个环境变量　{} 个模型　{} 个投影情景</p><span>{}　·　{}　·　{}　·　seed {}</span></header>"#,
        rows.len(),
        fit.bundle.variables.len(),
        names.len(),
        p.scenarios.len(),
        esc(&p.response),
        esc(&p.cv),
        esc(&p.ensemble),
        p.seed
    );
    doc.push_str(
        r#"<section><a href="statistics.html">分组统计、置换重要性和指标说明 →</a></section>"#,
    );
    let (a, b) = p.keys();
    let _=write!(doc,"<section><h2>折外评估</h2><table><tr><th>模型</th><th>{a}</th><th>{b}</th><th>参与集成</th></tr>");
    for (i, name) in names.iter().enumerate() {
        let scores = &fit.report[name]["out_of_fold"]["raw"];
        let _ = write!(
            doc,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(name),
            fmt(&scores[a]),
            fmt(&scores[b]),
            if fit.bundle.selected.contains(&i) {
                "是"
            } else {
                "否"
            }
        );
    }
    doc.push_str("</table><p>上表由各模型的留出预测计算。若用折外分数选模或加权，应另行保留独立测试数据验证集成模型。</p><div class=grid>");
    for key in [a, b] {
        let groups = names
            .iter()
            .map(|name| {
                let fold_values = fit.report[name]["folds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|f| f["validation"]["raw"][key].as_f64())
                    .collect();
                (name.clone(), fold_values)
            })
            .collect::<Vec<_>>();
        let _ = write!(
            doc,
            "<figure><figcaption>{key} · 各折分布</figcaption>{}</figure>",
            boxplot(&groups)
        );
    }
    doc.push_str("</div><small>线段表示全距，色带表示四分位区间，竖线为中位数，橙点和数字为均值。单折仅显示该折数值。</small></section>");
    let _=write!(doc,"<p>并行训练上限 {}，本次允许 {}，实际同时处理最多 {} 项。拟合与重载共 {} 项，其中单独运行的 MAXENT 任务 {} 项。</p>",p.workers,fit.execution.worker_limit,fit.execution.peak_active,fit.execution.jobs,fit.execution.serial_maxent_jobs);
    doc.push_str(&super::settings::tuning_table(fit, true));
    doc.push_str("<details><summary>已拟合模型与逐折预测</summary><p>查看各次训练所用的样本量、模型文件及预测值。全数据拟合使用同一个模型包。校准系数和阈值可在 <a href=\"fitted_models.csv\">模型清单</a> 中核查。</p>");
    if p.scale_models {
        doc.push_str("<p>Probit 校准仅使用对应训练集的预测和观测值。SRE 不作校准。</p>");
    }
    for method in ["RF", "RFd"] {
        if root.join(format!("{method}_votes.csv")).is_file() {
            doc.push_str(&format!(r#"<p><a href="{method}_votes.csv">{method} 逐样本投票表</a> · 查看校准前票数和并列情况。各折的投票表保存在相应模型目录。</p>"#));
        }
    }
    if (p.reference_options || p.bigboss_options || p.tree.rf_reference)
        && !p.binary()
        && !p.factor()
        && names.iter().any(|n| n == "RF")
    {
        doc.push_str(r#"<p>回归森林采用参考抽样。响应相同的节点可能出现零增益分裂。<a href="metrics.json">核对各折 forest.boundary_repairs 记录的边界调整次数</a>。</p>"#);
    }
    if names.iter().any(|n| n == "DNN") {
        let chosen = p.options_for("DNN");
        let net = &chosen.parameters;
        doc.push_str(&format!(r#"<p>DNN 隐层激活 {}，优化器 {}，学习率 {}。各折的批大小、轮数和种子见 <a href="metrics.json">dnn_training</a>。</p>"#,esc(&net.dnn_activation),esc(&net.dnn_optimizer),net.learning_rate));
    }
    if p.bigboss_options {
        doc.push_str("<p>已沿用旧工程的 Bigboss 参数映射。查看 <a href=\"metrics.json\">各模型的参数来源与 GBM 内层选树记录</a>。未映射的算法沿用手动参数。</p>");
    }
    if p.reference_options {
        doc.push_str("<p>已启用按算法设置的参考参数。查看 <a href=\"metrics.json\">参数与调参记录</a> 了解各模型的设置。</p>");
    }
    doc.push_str("<div class=scroll><table><tr><th>模型</th><th>拟合</th><th>训练</th><th>验证</th><th>独立评估</th><th>校准</th><th>结果</th></tr>");
    for row in csv::Reader::from_path(root.join("fitted_models.csv"))?.records() {
        let row = row?;
        let method = if row[6].eq("probit") { "Probit" } else { "—" };
        let which = if &row[1] == "allRun" {
            "全部数据"
        } else {
            &row[1]
        };
        let _=write!(doc,"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{method}</td><td><a href=\"{}\">模型</a>　<a href=\"{}\">逐行预测</a></td></tr>",esc(&row[0]),esc(which),esc(&row[2]),esc(&row[3]),esc(&row[4]),esc(&row[5]),esc(&row[12]));
    }
    doc.push_str("</table></div></details>");
    let mut importance = BTreeMap::<(String, String), Vec<f64>>::new();
    for item in csv::Reader::from_path(root.join("importance.csv"))?.records() {
        let r = item?;
        if let Ok(v) = r[3].parse::<f64>() {
            importance
                .entry((r[0].into(), r[1].into()))
                .or_default()
                .push(v);
        }
    }
    let mut curves = BTreeMap::<(String, String), Vec<(f64, f64)>>::new();
    for item in csv::Reader::from_path(root.join("curves.csv"))?.records() {
        let r = item?;
        curves
            .entry((r[0].into(), r[1].into()))
            .or_default()
            .push((r[2].parse()?, r[3].parse()?));
    }
    let mut residuals = csv::Writer::from_path(root.join("residuals.csv"))?;
    residuals.write_record([
        "model",
        "pixel_id",
        "fold",
        "response",
        "held_out",
        "residual_or_misclassification",
    ])?;
    for (i, name) in names.iter().enumerate() {
        if !p.include_diagnostics(name) {
            continue;
        }
        let mut errors = vec![];
        let mut indices = vec![];
        for (obs, &value) in rows.iter().zip(&fit.oof[i]) {
            if !value.is_finite() {
                continue;
            }
            let residual = if p.factor() {
                f64::from(obs.y != value)
            } else {
                obs.y - value
            };
            residuals.serialize((name, obs.id, obs.fold, obs.y, value, residual))?;
            errors.push((value, residual));
            indices.push((obs.source.unwrap_or(obs.id as usize)) as f64);
        }
        let g = fit
            .bundle
            .variables
            .iter()
            .map(|v| {
                (
                    v.clone(),
                    importance
                        .remove(&(name.clone(), v.clone()))
                        .unwrap_or_default(),
                )
            })
            .collect::<Vec<_>>();
        let caption = if p.factor() {
            "预测类别与误分类标记"
        } else {
            "折外拟合值与残差"
        };
        let _=write!(doc,"<details open><summary>{}　变量分析与模型诊断</summary><div class=grid><figure><figcaption>置换重要性 · 1 − r</figcaption>{}</figure><figure><figcaption>{caption}</figcaption>{}</figure>",esc(name),boxplot(&g),line(&errors,true));
        if !p.factor() {
            let mut r2 = BTreeMap::<String, Vec<f64>>::new();
            for record in csv::Reader::from_path(root.join("fit_statistics.csv"))?.records() {
                let record = record?;
                if &record[0] != name || &record[1] == "allRun" {
                    continue;
                }
                for (i, key) in [(4, "R²"), (5, "调整 R²")] {
                    if let Ok(score) = record[i].parse::<f64>() {
                        let ds = match &record[2] {
                            "calibration" => "校准",
                            "validation" => "验证",
                            _ => "外部",
                        };
                        r2.entry(format!("{ds} {key}")).or_default().push(score)
                    }
                }
            }
            doc.push_str(&super::diagnostics::panels(
                &errors,
                &indices,
                &r2.into_iter().collect::<Vec<_>>(),
            )?);
        }
        for v in &fit.bundle.variables {
            if let Some(points) = curves.remove(&(name.clone(), v.clone())) {
                let _ = write!(
                    doc,
                    "<figure><figcaption>{} · 响应曲线</figcaption>{}</figure>",
                    esc(v),
                    line(&points, false)
                );
            }
        }
        let _=write!(doc,"</div><small>其他连续变量固定策略为 {}，分类变量固定为众数。散点图至多展示 450 条记录。逐折预测与残差见 model_analysis.csv。</small></details>",esc(&p.curve_fixed));
    }
    residuals.flush()?;
    for name in p.scenarios.keys() {
        let file = root.join(name).join("range.json");
        if !file.try_exists()? {
            continue;
        }
        let stats: serde_json::Value = serde_json::from_slice(&fs::read(file)?)?;
        let cats = [
            ("Loss", "丧失", "#bc5435"),
            ("Stable_Abs", "持续不适生", "#cbd5d7"),
            ("Stable_Pres", "持续适生", "#256855"),
            ("Gain", "新增", "#d5ac44"),
        ];
        let total = cats
            .iter()
            .map(|(k, _, _)| stats[k].as_f64().unwrap_or(0.))
            .sum::<f64>();
        let _ = write!(
            doc,
            "<section><h2>{}　范围变化</h2><svg viewBox=\"0 0 900 40\">",
            esc(name)
        );
        let mut start = 0.;
        for (key, caption, color) in cats {
            let v = stats[key].as_f64().unwrap_or(0.);
            let width = v / total.max(1.) * 900.;
            let _ = write!(
                doc,
                r#"<rect x="{start:.3}" y="1" width="{width:.3}" height="36" fill="{color}"><title>{caption} {v}</title></rect>"#
            );
            start += width;
        }
        doc.push_str("</svg><p>");
        for (key, caption, _) in cats {
            let _ = write!(doc, "{caption} {:.0}　", stats[key].as_f64().unwrap_or(0.));
        }
        doc.push_str(
            "</p><small>统计单位为两期共同有效像元。面积见 range.json。</small></section>",
        );
    }
    doc.push_str(odmap);
    doc.push_str("</html>");
    fs::write(root.join("report.html"), doc)?;
    Ok(())
}
pub(super) fn surfaces(
    stage: &Path,
    bundle: &super::Bundle,
    base: &[f64],
    factors: &BTreeMap<usize, Vec<f64>>,
    progress: &super::Progress,
    project: &super::Project,
) -> Result<()> {
    let resolution = project.surface_points;
    let mut csv = csv::Writer::from_path(stage.join("bivariate.csv"))?;
    csv.write_record(["model", "x_variable", "y_variable", "x", "y", "prediction"])?;
    let mut doc = format!(
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline'"><title>双变量响应</title><style>{CSS}</style><h1>双变量响应</h1><p>横轴和纵轴分别从左到右、从下到上递增。每幅图独立缩放，浅黄色表示较小值，深绿色表示较大值。</p>"#
    );
    let values = |i: usize| {
        factors.get(&i).cloned().unwrap_or_else(|| {
            let (lo, hi) = bundle.ranges[i];
            (0..resolution)
                .map(|k| {
                    if k + 1 == resolution {
                        hi
                    } else {
                        lo + (hi - lo) * k as f64 / (resolution - 1) as f64
                    }
                })
                .collect::<Vec<_>>()
        })
    };
    if base.len() < 2 {
        return Err("双变量响应需要至少两个环境变量".into());
    }
    for (name, fit) in bundle.names.iter().zip(&bundle.fits) {
        if !project.include_diagnostics(name) {
            continue;
        }
        let _ = write!(
            doc,
            "<details open><summary>{}</summary><div class=grid>",
            esc(name)
        );
        for i in 0..base.len() {
            if !project.include_curve(&bundle.variables[i]) {
                continue;
            }
            let x = values(i);
            for j in i + 1..base.len() {
                if !project.include_curve(&bundle.variables[j]) {
                    continue;
                }
                progress.check()?;
                let y = values(j);
                let mut row = base.to_vec();
                let mut preds = vec![];
                let mut min = f64::INFINITY;
                let mut max = f64::NEG_INFINITY;
                for &v in y.iter().rev() {
                    for &u in &x {
                        row[i] = u;
                        row[j] = v;
                        let p = fit.predict(&row);
                        if !p.is_finite() {
                            return Err("双变量响应预测无效".into());
                        }
                        min = min.min(p);
                        max = max.max(p);
                        preds.push(p);
                        csv.serialize((name, &bundle.variables[i], &bundle.variables[j], u, v, p))?;
                    }
                }
                let _ = write!(
                    doc,
                    "<figure><figcaption>{} × {}</figcaption><svg viewBox=\"0 0 360 304\">",
                    esc(&bundle.variables[i]),
                    esc(&bundle.variables[j])
                );
                let (w, h) = (275. / x.len() as f64, 242. / y.len() as f64);
                for (k, &v) in preds.iter().enumerate() {
                    let t = (v - min) / (max - min).max(1e-12);
                    let _ = write!(
                        doc,
                        r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="#{:02x}{:02x}{:02x}"><title>{v:.5}</title></rect>"##,
                        65. + (k % x.len()) as f64 * w,
                        10. + (k / x.len()) as f64 * h,
                        w + 0.1,
                        h + 0.1,
                        (248. - 232. * t) as u8,
                        (230. - 135. * t) as u8,
                        (168. - 78. * t) as u8
                    );
                }
                let _ = write!(
                    doc,
                    r#"<text x="2" y="24">{:.3}</text><text x="2" y="248">{:.3}</text><text x="65" y="270">{:.3}</text><text x="340" y="270" text-anchor="end">{:.3}</text><text x="65" y="294">预测范围  {min:.4} – {max:.4}</text></svg></figure>"#,
                    y[y.len() - 1],
                    y[0],
                    x[0],
                    x[x.len() - 1]
                );
            }
        }
        doc.push_str("</div></details>");
    }
    csv.flush()?;
    doc.push_str("</html>");
    fs::write(stage.join("bivariate.html"), doc)?;
    Ok(())
}

#[cfg(test)]
mod report_theme_tests {
    #[test]
    fn reports_support_narrow_windows_dark_systems_and_print() {
        let css = super::CSS;
        for rule in [
            "prefers-color-scheme: dark",
            "scrollbar-width:thin",
            "@media print",
            "min(100%,",
        ] {
            assert!(css.contains(rule), "missing {rule}");
        }
    }
}
