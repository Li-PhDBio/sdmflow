//! Read-only geographic analyses and atomically staged research-area products.
use crate::{
    project::{self, Progress, Project},
    Grid, Layer, Result,
};
use sdmflow_engine::geometry::Point;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

mod area;
mod outline;
mod polygon;
mod preview;
mod range;
pub use area::accessible_area;
pub use preview::{landscape, Preview};
pub use range::spatial_range;

fn check(progress: &Progress) -> Result<()> {
    if progress.cancelled() {
        return Err("SDMFLOW_CANCELLED: 已取消地理分析".into());
    }
    Ok(())
}

struct Landscape {
    grid: Grid,
    names: Vec<String>,
    layers: Vec<Layer>,
    mask: Option<Layer>,
}
struct Band<'a> {
    layers: Vec<&'a [f64]>,
    mask: Option<&'a [f64]>,
}
impl Band<'_> {
    fn valid(&self, col: usize) -> bool {
        self.mask.is_none_or(|m| m[col] > 0.) && self.layers.iter().all(|v| v[col].is_finite())
    }
}
impl Landscape {
    fn open(p: &Project) -> Result<Self> {
        let (grid, names, layers) = project::geography_layers(p)?;
        let cells = u64::from(grid.width) * u64::from(grid.height);
        if cells > 25_000_000 || cells * layers.len() as u64 > 150_000_000 {
            return Err("SDMFLOW_GEO_LIMIT: 超过 2500 万网格像元或 1.5 亿图层值，请先裁剪".into());
        }
        let mut mask = p.mask.as_deref().map(Layer::open).transpose()?;
        if let Some(m) = &mut mask {
            m.align(&grid, &p.alignment, true)?;
        }
        Ok(Self {
            grid,
            names,
            layers,
            mask,
        })
    }
    fn row(&mut self, y: u32) -> Result<Band<'_>> {
        let layers = self
            .layers
            .iter_mut()
            .map(|l| l.row(y))
            .collect::<Result<_>>()?;
        let mask = self.mask.as_mut().map(|m| m.row(y)).transpose()?;
        Ok(Band { layers, mask })
    }
}

fn centre(g: &Grid, col: usize, row: u32) -> Point {
    Point {
        lon: crate::longitude(g.x + (col as f64 + 0.5) * g.dx),
        lat: g.y - (row as f64 + 0.5) * g.dy,
    }
}

fn pixel(g: &Grid, p: Point) -> Option<u32> {
    let x = g.column(p.lon).floor();
    let y = ((g.y - p.lat) / g.dy).floor();
    ((0. ..g.width as f64).contains(&x) && (0. ..g.height as f64).contains(&y))
        .then(|| y as u32 * g.width + x as u32)
}

const RESPONSE: &[&str] = &[
    "response",
    "presence",
    "pa",
    "presence_absence",
    "occurrencestatus",
    "出现",
    "有无",
];

struct Site {
    point: Point,
    fields: csv::StringRecord,
}

struct Sites {
    headers: csv::StringRecord,
    data: Vec<Site>,
}

fn column(header: &csv::StringRecord, keys: &[&str]) -> Result<Option<usize>> {
    let mut found = header
        .iter()
        .enumerate()
        .filter(|(_, h)| keys.iter().any(|s| h.trim().eq_ignore_ascii_case(s)));
    let col = found.next().map(|v| v.0);
    if found.next().is_some() {
        return Err(format!("SDMFLOW_GEO_COLUMN: 列名重复 {}", keys[0]).into());
    }
    Ok(col)
}

fn required(header: &csv::StringRecord, keys: &[&str]) -> Result<usize> {
    column(header, keys)?.ok_or_else(|| format!("SDMFLOW_GEO_COLUMN: 缺少列 {}", keys[0]).into())
}

impl Sites {
    fn open(file: &Path, grid: Option<&Grid>, progress: &Progress) -> Result<Self> {
        if fs::metadata(file)?.len() > 64 * 1024 * 1024 {
            return Err("SDMFLOW_GEO_LIMIT: 记录表超过 64 MiB".into());
        }
        let mut reader = csv::Reader::from_path(file)?;
        let headers = reader.headers()?.clone();
        if headers.len() > 512 {
            return Err("SDMFLOW_GEO_LIMIT: 记录表超过 512 列".into());
        }
        let cx = required(&headers, &["longitude", "lon", "decimallongitude", "经度"])?;
        let cy = required(&headers, &["latitude", "lat", "decimallatitude", "纬度"])?;
        let species = column(&headers, &["species", "scientificname", "物种"])?;
        let mut data: Vec<Site> = Vec::new();
        for (i, record) in reader.records().enumerate() {
            if i % 256 == 0 {
                check(progress)?;
            }
            if i >= 150_000 || (i + 1) * headers.len() > 6_000_000 {
                return Err("SDMFLOW_GEO_LIMIT: 记录表超过 150000 行或 600 万个字段".into());
            }
            let fields = record?;
            if let Some(s) = species {
                if fields[s].trim().is_empty()
                    || data
                        .first()
                        .is_some_and(|a| a.fields[s].trim() != fields[s].trim())
                {
                    return Err(
                        format!("SDMFLOW_GEO_SPECIES: 第 {} 行物种名缺失或不一致", i + 2).into(),
                    );
                }
            }
            let coord = |c: usize| fields[c].trim().parse::<f64>().unwrap_or(f64::NAN);
            let (lon, lat) = (coord(cx), coord(cy));
            let valid = grid.map_or_else(
                || (-180. ..=180.).contains(&lon),
                |g| g.accepts_longitude(lon),
            );
            if !valid || !(-90. ..=90.).contains(&lat) {
                return Err(format!(
                    "SDMFLOW_GEO_COORDINATES: 第 {} 行需要 WGS84 十进制经纬度",
                    i + 2
                )
                .into());
            }
            let point = Point::new(crate::longitude(lon), lat)?;
            data.push(Site { point, fields });
        }
        if data.is_empty() {
            return Err("SDMFLOW_GEO_EMPTY: 记录表为空".into());
        }
        Ok(Self { headers, data })
    }
}

fn response(raw: &str) -> Result<Option<f64>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "na" => Ok(None),
        "true" | "presence" | "present" | "有" | "出现" => Ok(Some(1.)),
        "false" | "absence" | "absent" | "无" => Ok(Some(0.)),
        text => text
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(Some)
            .ok_or_else(|| "SDMFLOW_GEO_RESPONSE: 响应值无效".into()),
    }
}

fn occurs(p: &Project, site: &Site, label: Option<usize>) -> Result<bool> {
    let Some(column) = label else {
        if p.response == "presence" {
            return Ok(true);
        }
        return Err("SDMFLOW_GEO_COLUMN: 缺少响应列，无法确定发生点".into());
    };
    let Some(y) = response(&site.fields[column])? else {
        return Ok(false);
    };
    let valid = match p.response.as_str() {
        "binary" | "presence" => y == 0. || y == 1.,
        "count" | "ordinal" => y >= 0. && y.fract() == 0.,
        "relative" => (0. ..=1.).contains(&y),
        "abundance" => y >= 0.,
        _ => false,
    };
    if !valid {
        return Err("SDMFLOW_GEO_RESPONSE: 响应值与所选数据类型不符".into());
    }
    Ok(y > 0.)
}
