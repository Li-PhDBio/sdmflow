//! Tabulate an existing binary or change product against an exactly matching zone grid.
use crate::{atlas::Kind, Grid, Layer, Result};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

const MAX_REGIONS: usize = 4096;
const RADIUS_KM: f64 = 6371.0088;
const SAFE_INTEGER: f64 = 9_007_199_254_740_991.;

#[derive(Default)]
struct Tally {
    count: u64,
    area: f64,
    correction: f64,
}

impl Tally {
    // Compensate repeated additions of small, high-latitude cells.
    fn add(&mut self, n: u64, area: f64) {
        self.count += n;
        let increment = area - self.correction;
        let total = self.area + increment;
        self.correction = (total - self.area) - increment;
        self.area = total;
    }
}

type Regions = BTreeMap<i64, [Tally; 4]>;

fn product(layer: &Path) -> Result<(&'static str, Vec<&'static str>)> {
    let kind = Kind::for_path(layer);
    let basis = match kind {
        Kind::Binary => return Ok(("binary", vec!["不适生", "适生"])),
        Kind::Change => "binary_occupancy",
        Kind::NumericChange => "numeric_change",
        Kind::OrdinalChange => "ordinal_grade",
        Kind::UnknownChange => {
            return Err("SDMFLOW_REGION_BASIS: 变化图缺少有效的 range.json 统计依据".into())
        }
        _ => return Err("SDMFLOW_REGION_LAYER: 请选择已导出的二值或变化图层".into()),
    };
    let labels = (-2..=1)
        .filter_map(|code| kind.label(f64::from(code)))
        .collect::<Vec<_>>();
    if labels.len() != 4 {
        return Err("SDMFLOW_REGION_BASIS".into());
    }
    Ok((basis, labels))
}

fn geographic(path: &Path) -> Result<Layer> {
    let layer = Layer::open(path)?;
    if layer.projection.is_some() {
        return Err("SDMFLOW_REGION_CRS: 图层及区划必须均为 EPSG:4326 经纬度栅格".into());
    }
    Ok(layer)
}

fn cell_area(grid: &Grid, y: u32) -> f64 {
    let top = (grid.y - f64::from(y) * grid.dy).to_radians();
    let bottom = top - grid.dy.to_radians();
    RADIUS_KM.powi(2) * grid.dx.to_radians() * (top.sin() - bottom.sin()).abs()
}

fn scan(map: &mut Layer, zones: &mut Layer, change: bool) -> Result<Regions> {
    if map.grid != zones.grid {
        return Err("SDMFLOW_REGION_GRID: 行列数、分辨率和网格原点须完全一致，未自动重采样".into());
    }
    let mut regions = Regions::new();
    let low = if change { -2. } else { 0. };
    for y in 0..map.grid.height {
        let area = cell_area(&map.grid, y);
        let values = map.row(y)?;
        let ids = zones.row(y)?;
        for (x, (&value, &id)) in values.iter().zip(ids).enumerate() {
            // Validate each layer's finite cells, even outside the other layer's mask.
            if id.is_finite() && (id.fract() != 0. || id.abs() > SAFE_INTEGER) {
                return Err(format!(
                    "SDMFLOW_REGION_ID: 第 {} 行第 {} 列的区号 {id} 不是可精确表示的整数",
                    y + 1,
                    x + 1
                )
                .into());
            }
            if value.is_finite() && (value.fract() != 0. || !(low..=1.).contains(&value)) {
                return Err(format!("SDMFLOW_REGION_CLASS: 第 {} 行第 {} 列的分类值 {value} 不属于 {low} 至 1 的整数",y+1,x+1).into());
            }
            if !id.is_finite() || !value.is_finite() {
                continue;
            }
            regions.entry(id as i64).or_default()[(value - low) as usize].add(1, area);
            if regions.len() > MAX_REGIONS {
                return Err(format!("SDMFLOW_REGION_LIMIT: 共同有效区域超过 {MAX_REGIONS} 个区号，请缩小范围或合并类别").into());
            }
        }
    }
    if regions.is_empty() {
        return Err("SDMFLOW_REGION_NO_OVERLAP: 两图没有共同有效像元".into());
    }
    Ok(regions)
}

/// The first three columns are zone id, common valid cells and spherical area.
/// NoData in either layer is excluded. Zero is a valid id unless tagged NoData.
pub fn zonal_summary(layer: &Path, zones: &Path) -> Result<Value> {
    let (basis, labels) = product(layer)?;
    let mut map = geographic(layer)?;
    let mut regions = geographic(zones)?;
    let bins = scan(&mut map, &mut regions, labels.len() == 4)?;
    let mut columns = vec![
        String::from("区号"),
        "有效像元".into(),
        "有效面积（km²）".into(),
    ];
    for label in &labels {
        columns.push(format!("{label}像元"));
        columns.push(format!("{label}面积（km²）"));
    }
    let mut total = Tally::default();
    let mut rows = Vec::with_capacity(bins.len());
    for (id, counts) in bins {
        let cells = counts.iter().map(|v| v.count).sum::<u64>();
        let area = counts.iter().map(|v| v.area).sum::<f64>();
        total.add(cells, area);
        let mut row = vec![json!(id), json!(cells), json!(area)];
        for item in &counts[..labels.len()] {
            row.push(json!(item.count));
            row.push(json!(item.area));
        }
        rows.push(row);
    }
    Ok(json!({"basis":basis,"columns":columns,"rows":rows,
        "common_cells":total.count,"area_km2":total.area,"sphere_radius_km":RADIUS_KM,
        "zone_limit":MAX_REGIONS}))
}
