use super::*;
use std::fmt::Write as _;
mod centroid;
pub(crate) fn grid(
    file: &Path,
    g: &Grid,
    progress: &Progress,
    mut fill: impl FnMut(u32, &mut [f32]) -> Result<()>,
) -> Result<()> {
    let mut output = BufWriter::new(File::create(file)?);
    let mut enc = TiffEncoder::new(&mut output)?;
    let mut img = enc.new_image::<Gray32Float>(g.width, g.height)?;
    img.rows_per_strip(1)?;
    let tags = img.encoder();
    tags.write_tag(Tag::ModelPixelScaleTag, &[g.dx, g.dy, 0.][..])?;
    tags.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., g.x, g.y, 0.][..])?;
    tags.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )?;
    tags.write_tag(Tag::GdalNodata, "-9999")?;
    let mut row = vec![-9999.; g.width as usize];
    for y in 0..g.height {
        if y % 32 == 0 {
            progress.check()?;
        }
        row.fill(-9999.);
        fill(y, &mut row)?;
        img.write_strip(&row)?;
    }
    img.finish()?;
    drop(enc);
    output.flush()?;
    Ok(())
}
pub(in crate::project) fn describe(r: &Range, areas: [f64; 4], ordinal: bool) -> Value {
    let total = r.loss + r.stable_pres + r.stable_abs + r.gain;
    let mut data = json!(r.report());
    data["km2"] = json!({"loss":areas[0],"stable_presence":areas[1],"stable_absence":areas[2],"gain":areas[3],"sphere_radius_km":centroid::RADIUS_KM});
    data["common_cells"] = json!(total);
    data["status"] = json!(if total == 0 { "no_common_cells" } else { "ok" });
    data["basis"] = json!(if ordinal {
        "ordinal_grade"
    } else {
        "binary_occupancy"
    });
    data["percentage_status"] = json!(if total == 0 {
        "no_common_cells"
    } else if r.loss + r.stable_pres == 0 {
        "zero_baseline"
    } else {
        "ok"
    });
    data
}
fn pair(
    dir: &Path,
    a: &str,
    b: &str,
    name: &str,
    ordinal: bool,
    folder: &Path,
    progress: &Progress,
) -> Result<Value> {
    let mut first = Layer::open(&dir.join(a).join(format!("{name}.tif")))?;
    let mut last = Layer::open(&dir.join(b).join(format!("{name}.tif")))?;
    if first.grid != last.grid {
        return Ok(
            json!({"status":"different_grid","centroid":centroid::Pair::default().report(ordinal,None)}),
        );
    }
    let g = first.grid.clone();
    let mut r = Range::default();
    let mut occupancy = Range::default();
    let mut centers = centroid::Pair::new(&g);
    let mut areas = [0.; 4];
    fs::create_dir_all(folder)?;
    grid(&folder.join("change.tif"), &g, progress, |y, row| {
        let top = (g.y - y as f64 * g.dy).to_radians();
        let km = centroid::RADIUS_KM.powi(2)
            * g.dx.to_radians()
            * (top.sin() - (top - g.dy.to_radians()).sin()).abs();
        let mut observe = centers.row(g.y - (f64::from(y) + 0.5) * g.dy, km);
        for (col, ((out, &x), &z)) in row
            .iter_mut()
            .zip(first.row(y)?)
            .zip(last.row(y)?)
            .enumerate()
        {
            if !x.is_finite() || !z.is_finite() {
                continue;
            }
            let (from, to) = if ordinal {
                (x > 0., z > 0.)
            } else {
                (x >= 0.5, z >= 0.5)
            };
            observe(col, from, to);
            let delta = if ordinal {
                occupancy.observe(from, to);
                r.ordinal(x as usize, z as usize)
            } else {
                r.observe(from, to)
            };
            *out = delta as f32;
            areas[(delta + 2) as usize] += km;
        }
        Ok(())
    })?;
    let mut stats = describe(&r, areas, ordinal);
    stats["centroid"] = centers.report(ordinal, stats["common_cells"].as_u64());
    let mut layers = vec!["change"];
    if ordinal {
        stats["nonzero_occupancy"] = json!(occupancy.report());
        layers.push("difference");
        grid(&folder.join("difference.tif"), &g, progress, |y, row| {
            for ((out, &x), &z) in row.iter_mut().zip(first.row(y)?).zip(last.row(y)?) {
                if x.is_finite() && z.is_finite() {
                    *out = (z - x) as f32
                }
            }
            Ok(())
        })?;
    }
    save(
        &folder.join("layers.json"),
        &json!({"outputs":layers,"from":a,"to":b,"source":name,"valid_pixels":stats["common_cells"],"output_epsg":4326}),
    )?;
    Ok(stats)
}
pub(super) fn compare(
    p: &Project,
    _model: &Bundle,
    dir: &Path,
    raster: &[String],
    cols: &[thresholds::Product],
    progress: &Progress,
) -> Result<Vec<Value>> {
    let mut rows = vec![];
    let ordinal = p.response == "ordinal";
    if !ordinal && !p.binary() {
        return Ok(rows);
    }
    let mut pairs = p.range_pairs.clone();
    if pairs.is_empty() && raster.iter().any(|k| k == "current") {
        for k in raster.iter().filter(|k| *k != "current") {
            pairs.push(["current".into(), k.clone()])
        }
    }
    let mut targets = vec![(
        "ensemble",
        if ordinal { "ordinal" } else { "default" },
        if ordinal { "prediction" } else { "binary" },
        p.binary().then_some(p.cutoff),
    )];
    for c in cols.iter().filter(|c| !c.filtered) {
        targets.push((&c.target, &c.metric, &c.output, Some(c.cutoff)));
    }
    if pairs.len() * targets.len() > 12000 {
        return Err("SDMFLOW_RANGE_LIMIT: 本次变化图超过 12000 张，请分批运行".into());
    }
    for [a, b] in pairs {
        progress.step(format!("范围变化  {a} → {b}"))?;
        for &(target, metric, name, cutoff) in &targets {
            progress.check()?;
            let rel = format!("ranges/R{:05}", rows.len() + 1);
            let folder = dir.join("projection").join(&rel);
            let mut v = pair(dir, &a, &b, name, ordinal, &folder, progress)?;
            v["from"] = json!(a);
            v["to"] = json!(b);
            v["metric"] = json!(metric);
            v["target"] = json!(target);
            v["cutoff"] = json!(cutoff);
            if v["status"] != "different_grid" {
                v["folder"] = json!(rel);
                save(&folder.join("range.json"), &v)?;
                // The automatic base comparison can also have a legacy per-scene summary.
                if p.range_pairs.is_empty()
                    && a == "current"
                    && matches!(metric, "default" | "ordinal")
                {
                    let file = dir.join(&b).join("range.json");
                    if file.is_file() {
                        let mut legacy = archive::json_file(&file)?;
                        legacy["centroid"] = v["centroid"].clone();
                        save(&file, &legacy)?;
                    }
                }
            }
            rows.push(v);
        }
    }
    Ok(rows)
}
fn field(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn text(v: &Value) -> String {
    if v.is_null() {
        "—".into()
    } else {
        esc(&field(v))
    }
}
fn selection(v: &Value) -> String {
    match v.as_str() {
        Some("different_grid") => "网格不一致，未计算".into(),
        Some("no_common_cells") => "无共同有效像元".into(),
        _ if v.is_null() => "—".into(),
        _ => "已计算".into(),
    }
}
pub(super) fn index(dest: &Path, v: &Value) -> Result<()> {
    save(&dest.join("index.json"), v)?;
    let mut html = String::from(
        r#"<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>投影与范围变化</title>
<style>:root{color-scheme:light dark;--link:#006b63;--rule:#d9e2e5;--bg:#f5f7f9;--panel:white;--ink:#172f45}@media(prefers-color-scheme:dark){:root{--link:#61dcca;--rule:#374952;--bg:#141c23;--panel:#1f2b35;--ink:#e5edf3}}*{box-sizing:border-box}body{margin:auto;max-width:1260px;padding:clamp(10px,3vw,34px);font:15px/1.7 'Segoe UI','Microsoft YaHei',sans-serif;background:var(--bg);color:var(--ink)}header,section{background:var(--panel);border:1px solid var(--rule);border-radius:16px;padding:clamp(12px,2vw,22px);margin-bottom:16px;overflow-wrap:anywhere}header{background:#113f40;color:white}h1,h2{margin:0;font-size:21px}h1{font-size:26px}.scroll{overflow:auto}table{font-size:14px;border-collapse:collapse;width:100%;white-space:nowrap}td,th{padding:9px;border-bottom:1px solid var(--rule);text-align:left}a{color:var(--link);text-underline-offset:.25em}small{opacity:.85}</style><header><h1>投影与范围变化</h1>"#,
    );
    let ranges = v["ranges"].as_array().ok_or("SDMFLOW_RANGE_INDEX")?;
    let good = ranges.iter().filter(|r| r["status"] == "ok").count();
    write!(
        html,
        "{} 项有效比较 · {} 项未计算或无共同像元</header>",
        good,
        ranges.len() - good
    )?;
    if let Some(jobs) = v["jobs"].as_array() {
        html.push_str("<section><h2>批量任务</h2><ul>");
        for job in jobs {
            write!(html,"<li><a href=\"../{}/projection/index.html\">{}</a>　{} 个情景 · {} 项阈值输出不可用</li>",text(&job["path"]),text(&job["id"]), job["scenarios"].as_array().map_or(0,Vec::len),job["unavailable"].as_array().map_or(0,Vec::len))?;
        }
        html.push_str("</ul></section>");
    }
    if v.get("scenarios").is_some() {
        html.push_str("<section><h2>情景预测</h2><p>每个情景使用相同的训练标定。<a href=\"thresholds.json\">训练阈值</a>　<a href=\"index.json\">输出与配对清单</a></p>");
        for scene in v["scenarios"].as_array().into_iter().flatten() {
            let key = text(&scene["name"]);
            write!(
                html,
                "<details><summary>{key}　<a href=\"../{key}/{}\">主预测</a></summary>",
                text(&scene["primary"])
            )?;
            if scene["raster"] == true {
                write!(html, "<a href=\"../{key}/layers.json\">全部图层</a>")?
            }
            for c in v["products"].as_array().into_iter().flatten() {
                let out = text(&c["output"]);
                let link = if scene["raster"] == true {
                    format!("<a href=\"../{key}/{out}.tif\">{out}</a>")
                } else {
                    out
                };
                write!(html, "<div>{link}　阈值 {}</div>", text(&c["cutoff"]))?;
            }
            html.push_str("</details>");
        }
        if let Some(skip) = v["unavailable"].as_array().filter(|v| !v.is_empty()) {
            write!(
                html,
                "<details open><summary>{} 项未生成，缺少可用训练阈值</summary>",
                skip.len()
            )?;
            for x in skip {
                write!(
                    html,
                    "<div>{} · {} · {} · {}</div>",
                    text(&x["target"]),
                    text(&x["metric"]),
                    if x["kind"] == "binary" {
                        "二值"
                    } else {
                        "过滤"
                    },
                    match x["reason"].as_str() {
                        Some("missing_member_calibration") => "旧归档缺少成员训练记录",
                        Some("single_class") => "训练样本仅有一个类别",
                        Some("no_common_training_rows") => "无共同训练行",
                        _ => "无法从训练值确定该指标的阈值",
                    }
                )?
            }
            html.push_str("</details>");
        }
        html.push_str("</section>");
    }
    let mut csv = csv::Writer::from_path(dest.join("ranges.csv"))?;
    let keys = [
        "job",
        "from",
        "to",
        "target",
        "metric",
        "cutoff",
        "status",
        "basis",
        "common_cells",
        "Loss",
        "Stable_Pres",
        "Stable_Abs",
        "Gain",
        "CurrentRangeSize",
        "FutureRangeSize.NoDisp",
        "FutureRangeSize.FullDisp",
        "PercLoss",
        "PercGain",
        "SpeciesRangeChange",
        "percentage_status",
        "folder",
    ];
    let mut header = keys.to_vec();
    header.extend([
        "loss_km2",
        "stable_presence_km2",
        "stable_absence_km2",
        "gain_km2",
    ]);
    csv.write_record(header)?;
    html.push_str("<section><h2>范围变化</h2><p><a href=\"ranges.csv\">下载面积、像元与变化率表</a>　仅统计两端共同有效的像元。基期为零时不计算百分比。二元显示丧失、稳定存在、稳定缺失、新增。等级响应依次表示下降、非零持平、零持平、上升，非零占据统计另见明细。</p>");
    if ranges.is_empty() {
        html.push_str("<p>本次没有空间配对。可添加两个栅格情景并指定起点和终点。</p>")
    } else {
        html.push_str("<div class=\"scroll\"><table><tr><th>任务 / 对象</th><th>起点 → 终点</th><th>指标</th><th>共同像元</th><th>丧失</th><th>稳定存在</th><th>稳定缺失</th><th>新增</th><th>净变化</th><th>结果</th></tr>");
    }
    for r in ranges {
        let mut fields = keys.iter().map(|&k| field(&r[k])).collect::<Vec<_>>();
        fields.extend(
            ["loss", "stable_presence", "stable_absence", "gain"]
                .iter()
                .map(|&k| field(&r["km2"][k])),
        );
        csv.write_record(fields)?;
        let link = if r["status"] == "ok" {
            let f = text(&r["folder"]);
            format!("<a href=\"{f}/change.tif\">变化图</a>　<a href=\"{f}/range.json\">明细</a>")
        } else {
            selection(&r["status"])
        };
        let percent = r["SpeciesRangeChange"]
            .as_f64()
            .map(|x| format!("{x:.2}%"))
            .unwrap_or_else(|| "—".into());
        write!(
            html,
            "<tr><td>{} {}</td><td>{} → {}</td><td>{}</td>",
            esc(&field(&r["job"])),
            text(&r["target"]),
            text(&r["from"]),
            text(&r["to"]),
            text(&r["metric"])
        )?;
        for k in ["common_cells", "Loss", "Stable_Pres", "Stable_Abs", "Gain"] {
            write!(html, "<td>{}</td>", text(&r[k]))?
        }
        write!(html, "<td>{percent}</td><td>{link}</td></tr>")?;
    }
    if !ranges.is_empty() {
        html.push_str("</table></div>")
    }
    csv.flush()?;
    if !ranges.is_empty() {
        centroid::export(dest, ranges)?;
        html.push_str(r#"<p><a href="centroids.csv">下载适生区质心位移表</a>　仅对共同有效像元，按球面像元面积加权计算单位向量均值。有序等级按非零占据计算。位移为大圆距离（km），初始方位角从真北顺时针计。没有可用质心时距离留空，质心重合时距离为 0，方位角留空。</p>"#);
    }
    html.push_str("</section></html>");
    fs::write(dest.join("index.html"), html)?;
    Ok(())
}
