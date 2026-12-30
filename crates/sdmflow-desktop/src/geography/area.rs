use super::outline::Outline;
use super::*;
use sdmflow_engine::geometry::{Polygon, Region};
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options {
    method: String,
    buffer_km: Option<f64>,
    group_by: Option<String>,
    #[serde(default)]
    groups: Vec<String>,
    geojson: Option<Value>,
    bounds: Option<[f64; 4]>,
}

impl Options {
    fn check(&self) -> Result<()> {
        if !matches!(
            self.method.as_str(),
            "mcp" | "bmcp" | "buffer" | "bbox" | "polygon"
        ) {
            return Err("SDMFLOW_AREA_METHOD: 未知可达区方法".into());
        }
        if matches!(self.method.as_str(), "buffer" | "bmcp") != self.buffer_km.is_some()
            || self
                .buffer_km
                .is_some_and(|k| !k.is_finite() || k <= 0. || k > 20038.)
        {
            return Err(
                "SDMFLOW_AREA_BUFFER: 点缓冲或凸包缓冲必须提供大于 0 且不超过 20038 km 的距离"
                    .into(),
            );
        }
        if (self.method == "polygon") != self.geojson.is_some()
            || (self.method == "bbox") != self.bounds.is_some()
        {
            return Err("SDMFLOW_AREA_POLYGON: 手绘面须提供 geojson，矩形范围须提供 bounds".into());
        }
        if self.groups.len() > 128
            || self.groups.iter().any(|v| v.trim().is_empty())
            || self.groups.iter().collect::<HashSet<_>>().len() != self.groups.len()
            || (!self.groups.is_empty() && self.group_by.is_none())
        {
            return Err("SDMFLOW_AREA_GROUP: 需要分组列，最多 128 个不重复的非空组名".into());
        }
        Ok(())
    }
    fn derived_from_points(&self) -> bool {
        matches!(self.method.as_str(), "mcp" | "bmcp" | "buffer")
    }
}

struct Input {
    sites: Sites,
    reasons: Vec<Option<&'static str>>,
    anchors: HashSet<u32>,
    groups: BTreeMap<String, Vec<Point>>,
}

impl Input {
    fn load(p: &Project, cfg: &Options, g: &Grid, progress: &Progress) -> Result<Self> {
        let sites = Sites::open(&p.observations, Some(g), progress)?;
        let key = cfg
            .group_by
            .as_deref()
            .map(|c| required(&sites.headers, &[c.trim()]))
            .transpose()?;
        let label = column(&sites.headers, RESPONSE)?;
        if cfg.derived_from_points() && p.response == "multiclass" {
            return Err(
                "SDMFLOW_AREA_RESPONSE: 无序类别不能推断发生点，请提供单独的发生记录或手绘范围"
                    .into(),
            );
        }
        let mut reasons = Vec::with_capacity(sites.data.len());
        let mut groups = BTreeMap::<String, Vec<Point>>::new();
        let mut anchors = HashSet::new();
        let mut found = HashSet::new();
        for (i, site) in sites.data.iter().enumerate() {
            let group = key.map_or("all", |k| site.fields[k].trim());
            if group.is_empty() || group.eq_ignore_ascii_case("NA") {
                return Err(format!("SDMFLOW_AREA_GROUP: 第 {} 行分组为空", i + 2).into());
            }
            if !cfg.groups.is_empty() && !cfg.groups.iter().any(|v| v == group) {
                reasons.push(Some("group_not_selected"));
                continue;
            }
            found.insert(group.to_string());
            if found.len() > 128 {
                return Err("SDMFLOW_AREA_LIMIT: 分组超过 128 个，请指定组名".into());
            }
            let id = pixel(g, site.point);
            reasons.push(id.is_none().then_some("outside_grid"));
            if !cfg.derived_from_points() {
                continue;
            }
            if occurs(p, site, label)? {
                groups.entry(group.to_owned()).or_default().push(site.point);
                if let Some(cell) = id {
                    anchors.insert(cell);
                }
            }
        }
        if cfg.groups.iter().any(|v| !found.contains(v)) {
            return Err("SDMFLOW_AREA_GROUP: 请求的组在记录表中不存在".into());
        }
        if cfg.derived_from_points() && (groups.is_empty() || groups.len() != found.len()) {
            return Err("SDMFLOW_AREA_EMPTY: 选定的分组没有发生点".into());
        }
        Ok(Self {
            sites,
            reasons,
            anchors,
            groups,
        })
    }

    fn region(&mut self, cfg: &Options) -> Result<Region> {
        if let Some(bounds) = cfg.bounds {
            return Ok(Region::bounds(bounds)?);
        }
        if let Some(json) = &cfg.geojson {
            return polygon::region(json);
        }
        let groups = std::mem::take(&mut self.groups);
        let km = cfg.buffer_km.unwrap_or_default();
        if cfg.method == "buffer" {
            let coords: Vec<_> = groups
                .into_values()
                .flatten()
                .map(|p| (p.lon, p.lat))
                .collect();
            return Ok(Region::point_buffer(&coords, km)?);
        }
        let mut polygons = Vec::new();
        for (group, points) in groups {
            polygons.push(Polygon::hull(points).map_err(|e| format!("{e}（组 {group}）"))?);
        }
        Ok(Region::Polygons(polygons, km))
    }

    fn classify(&mut self, region: &Region, g: &Grid) -> Vec<(u32, usize)> {
        let mut indices = Vec::new();
        for (i, site) in self.sites.data.iter().enumerate() {
            if self.reasons[i].is_some() {
                continue;
            }
            if !region.covers(site.point) {
                self.reasons[i] = Some("outside_geometry");
            } else if let Some(cell) = pixel(g, site.point) {
                indices.push((cell, i));
            }
        }
        indices.sort_unstable();
        indices
    }

    fn export(&self, dir: &Path, progress: &Progress) -> Result<usize> {
        let mut accepted = csv::Writer::from_path(dir.join("accepted.csv"))?;
        let mut excluded = csv::Writer::from_path(dir.join("excluded.csv"))?;
        accepted.write_record(&self.sites.headers)?;
        let mut header = self.sites.headers.clone();
        header.push_field("sdmflow_source_row");
        header.push_field("sdmflow_reason");
        excluded.write_record(&header)?;
        let mut count = 0;
        for (i, site) in self.sites.data.iter().enumerate() {
            if i % 256 == 0 {
                check(progress)?;
            }
            if let Some(reason) = self.reasons[i] {
                let mut row = site.fields.clone();
                row.push_field(&(i + 2).to_string());
                row.push_field(reason);
                excluded.write_record(&row)?;
            } else {
                accepted.write_record(&site.fields)?;
                count += 1;
            }
        }
        accepted.flush()?;
        excluded.flush()?;
        Ok(count)
    }
}

#[derive(Default)]
struct Totals {
    valid: usize,
    selected: usize,
    anchor_cells: usize,
    area: f64,
    outline: Outline,
}

fn rasterize(
    file: &Path,
    land: &mut Landscape,
    region: &Region,
    input: &mut Input,
    progress: &Progress,
) -> Result<Totals> {
    let g = land.grid.clone();
    let work = g.width as u64 * g.height as u64 + input.sites.data.len() as u64;
    if work.saturating_mul(region.cost() as u64) > 200_000_000 {
        return Err(
            "SDMFLOW_AREA_LIMIT: 范围与网格组合超出运算预算，请裁剪栅格、减少分组或简化边界".into(),
        );
    }
    let mut positions = input.classify(region, &g).into_iter().peekable();
    let mut totals = Totals::default();
    project::geography_grid(file, &g, progress, |y, row| {
        let band = land.row(y)?;
        let mut included = 0;
        for (x, out) in row.iter_mut().enumerate() {
            if !band.valid(x) {
                continue;
            }
            totals.valid += 1;
            let center = region.covers(centre(&g, x, y));
            let extra = !center && input.anchors.contains(&(y * g.width + x as u32));
            totals.anchor_cells += usize::from(extra);
            *out = if center || extra {
                included += 1;
                1.
            } else {
                0.
            };
        }
        let end = (y + 1) * g.width;
        while let Some((id, i)) = positions.next_if(|(id, _)| *id < end) {
            input.reasons[i] = match row[(id % g.width) as usize] {
                1. => None,
                0. => Some("cell_center_outside"),
                _ => Some("masked_or_nodata"),
            };
        }
        let top = (g.y - y as f64 * g.dy).to_radians();
        let area = 6371.0088_f64.powi(2)
            * g.dx.to_radians()
            * (top.sin() - (top - g.dy.to_radians()).sin()).abs();
        totals.selected += included;
        totals.area += included as f64 * area;
        totals.outline.feed(y as usize, row);
        Ok(())
    })?;
    if totals.selected == 0 {
        return Err("SDMFLOW_AREA_EMPTY: 可达区与共同有效网格没有交集".into());
    }
    Ok(totals)
}

// Hard links on the same filesystem publish without replacing any existing file.
// The mask is the last entry, so every completed mask has both companion tables.
fn publish(stage: &Path, dir: &Path, files: &[&str]) -> Result<()> {
    let mut linked = Vec::<PathBuf>::new();
    for name in files {
        let target = dir.join(name);
        if let Err(e) = fs::hard_link(stage.join(name), &target) {
            for file in linked {
                let _ = fs::remove_file(file);
            }
            return Err(format!("SDMFLOW_AREA_OUTPUT: 派生文件发布失败 {name} ({e})").into());
        }
        linked.push(target);
    }
    Ok(())
}

pub fn accessible_area(
    p: &Project,
    options: &Value,
    output: &Path,
    progress: &Progress,
) -> Result<Value> {
    check(progress)?;
    let cfg: Options = serde_json::from_value(options.clone())
        .map_err(|e| format!("SDMFLOW_AREA_OPTIONS: {e}"))?;
    cfg.check()?;
    let dir = output.parent().ok_or("SDMFLOW_AREA_OUTPUT")?;
    let file = output
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("SDMFLOW_AREA_OUTPUT")?;
    if !matches!(
        output.extension().and_then(|e| e.to_str()),
        Some("tif" | "tiff")
    ) {
        return Err("SDMFLOW_AREA_OUTPUT: 请指定 .tif 输出".into());
    }
    for name in [file, "accepted.csv", "excluded.csv", "area.geojson"] {
        if dir.join(name).try_exists()? {
            return Err(format!("SDMFLOW_OUTPUT_EXISTS: {name} 已存在").into());
        }
    }
    let mut land = Landscape::open(p)?;
    let g = land.grid.clone();
    let mut input = Input::load(p, &cfg, &g, progress)?;
    let groups = input.groups.len();
    let presence: usize = input.groups.values().map(Vec::len).sum();
    let region = input.region(&cfg)?;
    let staging = tempfile::Builder::new()
        .prefix(".partial-area-")
        .tempdir_in(dir)?;
    let tmp = staging.path();
    let totals = rasterize(&tmp.join(file), &mut land, &region, &mut input, progress)?;
    let accepted = input.export(tmp, progress)?;
    let outline = totals.outline.save(&g, tmp)?;
    let mut files = vec!["accepted.csv", "excluded.csv"];
    if outline {
        files.push("area.geojson");
    }
    files.push(file);
    check(progress)?;
    publish(tmp, dir, &files)?;
    Ok(json!({
        "method":cfg.method,"buffer_km":cfg.buffer_km,"group_by":cfg.group_by,"groups":cfg.groups,
        "source_groups":groups,"source_presences":presence,"output_epsg":4326,
        "grid":{"width":g.width,"height":g.height,"dx":g.dx,"dy":g.dy},
        "bounds":[g.x,g.y-g.dy*g.height as f64,g.x+g.dx*g.width as f64,g.y],
        "included_cells":totals.selected,"valid_cells":totals.valid,"area_km2":totals.area,
        "accepted_rows":accepted,"excluded_rows":input.sites.data.len()-accepted,
        "anchor_cells":totals.anchor_cells,"sphere_radius_km":6371.0088,"distance_radius_km":6378.137,
        "files":{"mask":file,"accepted":"accepted.csv","excluded":"excluded.csv","geometry":outline.then_some("area.geojson")},
        "geometry_kind":if outline {"mask_cell_runs"} else {"rectangle_limit"},
        "note":"按像元中心与共同有效掩膜取交集；点构建法额外保留有效发生点所在像元。凸包采用局部连续经度平面，缓冲采用球面距离。GeoJSON 以矩形拼接表达最终掩膜。请对派生记录及掩膜重新进行训练前核查。"
    }))
}
