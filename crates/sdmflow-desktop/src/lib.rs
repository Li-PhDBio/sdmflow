pub mod atlas;
mod crs;
pub mod example;
mod gdal_scale;
pub mod geography;
pub mod maxent_runner;
pub mod project;
pub mod regions;
use sdmflow_engine::{
    model_glm::{GlmConfig, GlmModel},
    model_trait::{compute_metrics, SdmModel, TrainingData},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};
use tiff::{
    decoder::{Decoder, DecodingResult, Limits},
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(Debug)]
pub struct Summary {
    pub presences: usize,
    pub background: usize,
    pub metrics: sdmflow_engine::evaluation::Measures,
    pub width: usize,
    pub height: usize,
    pub preview: Vec<u32>,
}

#[derive(Clone, PartialEq, Debug)]
struct Grid {
    width: u32,
    height: u32,
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
}
fn longitude(x: f64) -> f64 {
    if (-180. ..180.).contains(&x) {
        x
    } else {
        (x + 180.).rem_euclid(360.) - 180.
    }
}
impl Grid {
    fn accepts_longitude(&self, lon: f64) -> bool {
        (-180. ..=180.).contains(&lon)
            || (self.x + self.dx * self.width as f64 > 180.000001 && (180. ..360.).contains(&lon))
    }
    fn column(&self, lon: f64) -> f64 {
        let delta = lon - self.x;
        if (0. ..360.).contains(&delta) {
            delta / self.dx
        } else {
            delta.rem_euclid(360.) / self.dx
        }
    }
    fn periodic(&self) -> bool {
        (self.dx * self.width as f64 - 360.).abs() < 1e-7
    }
    fn horizontal(&self, row: &[f64], dx: f64) -> f64 {
        let pos = if self.periodic() {
            dx - 0.5
        } else {
            (dx - 0.5).clamp(0., self.width as f64 - 1.)
        };
        let a = (pos.floor() as i64).rem_euclid(self.width as i64) as usize;
        let b = (pos.ceil() as i64).rem_euclid(self.width as i64) as usize;
        let fraction = pos - pos.floor();
        row[a] * (1. - fraction) + row[b] * fraction
    }
}
struct Layer {
    projection: Option<crs::Projection>,
    decoder: Decoder<BufReader<File>>,
    grid: Grid,
    nodata: Option<f64>,
    transform: gdal_scale::Transform,
    chunk: (u32, u32),
    band_y: Option<u32>,
    buffer: Vec<f64>,
    target: Option<(Grid, bool)>,
    aligned: Vec<f64>,
    aligned_y: Option<u32>,
}

/// Inspect a file with the same CRS and physical-unit checks used for training.
/// For a projected source, bounds describe the derived longitude/latitude grid.
pub fn raster_metadata(path: &Path) -> Result<serde_json::Value> {
    let layer = Layer::open(path)?;
    let grid = &layer.grid;
    let epsg = layer.projection.as_ref().map_or(4326, |crs| crs.epsg);
    Ok(json!({
        "width": grid.width, "height": grid.height, "epsg": epsg,
        "bounds_epsg": 4326, "west": grid.x, "east": grid.x + grid.dx * f64::from(grid.width),
        "north": grid.y, "south": grid.y - grid.dy * f64::from(grid.height),
        "dx": grid.dx, "dy": grid.dy, "scale": layer.transform.scale,
        "offset": layer.transform.offset, "nodata": layer.nodata
    }))
}

impl Layer {
    fn open(path: &Path) -> Result<Self> {
        let mut lim = Limits::default();
        lim.decoding_buffer_size = 32 * 1024 * 1024;
        lim.intermediate_buffer_size = 32 * 1024 * 1024;
        let mut d = Decoder::new(BufReader::new(File::open(path)?))?.with_limits(lim);
        let (width, height) = d.dimensions()?;
        if width == 0
            || height == 0
            || width > 100000
            || height > 100000
            || u64::from(width) * u64::from(height) > 500_000_000
            || !matches!(d.colortype()?, tiff::ColorType::Gray(_))
            || d.find_tag(Tag::ModelTransformationTag)?.is_some()
            || d.find_tag_unsigned::<u16>(Tag::Orientation)?.unwrap_or(1) != 1
        {
            return Err("只接受北向上、单波段的中小型栅格".into());
        }
        let keys = d.get_tag_u16_vec(Tag::GeoKeyDirectoryTag)?;
        if keys.len() < 4 || keys.len() < 4 + keys[3] as usize * 4 {
            return Err("GeoTIFF 坐标标签损坏".into());
        }
        if keys[0] != 1 || keys[1] != 1 || keys[2] > 1 {
            return Err("SDMFLOW_CRS_VERSION: GeoKeyDirectory 版本无效".into());
        }
        let mut seen = std::collections::HashSet::new();
        for entry in keys[4..4 + keys[3] as usize * 4].chunks_exact(4) {
            if !seen.insert(entry[0])
                || entry[2] == 0
                || matches!(entry[0], 1024 | 1025 | 2048 | 2050 | 2054 | 3072 | 3076)
                    && (entry[1] != 0 || entry[2] != 1)
            {
                return Err(format!(
                    "SDMFLOW_CRS_KEY: GeoTIFF 坐标键 {} 重复或格式错误",
                    entry[0]
                )
                .into());
            }
        }
        if keys[4..4 + keys[3] as usize * 4]
            .chunks_exact(4)
            .any(|e| e[0] == 2050 && e[3] != 6326 || e[0] == 2054 && e[3] != 9102)
        {
            return Err("SDMFLOW_CRS_DATUM: 需要 WGS84 基准面与角度单位".into());
        }
        let key = |tag: u16| {
            keys[4..4 + keys[3] as usize * 4]
                .chunks_exact(4)
                .find(|k| k[0] == tag && k[1] == 0 && k[2] == 1)
                .map(|k| k[3])
        };
        if key(1025).unwrap_or(1) != 1 {
            return Err("SDMFLOW_PIXEL_IS_AREA".into());
        }
        let projected = match (key(1024), key(2048), key(3072)) {
            (Some(2), Some(4326), None) if key(2054).unwrap_or(9102) == 9102 => None,
            (Some(1), None | Some(4326), Some(code)) if key(3076).unwrap_or(9001) == 9001 => {
                Some(code)
            }
            _ => return Err("SDMFLOW_UNSUPPORTED_CRS: 坐标系、单位或地理标签不受支持".into()),
        };
        let s = d.get_tag_f64_vec(Tag::ModelPixelScaleTag)?;
        let t = d.get_tag_f64_vec(Tag::ModelTiepointTag)?;
        if s.len() < 2
            || t.len() != 6
            || s[0] <= 0.
            || s[1] <= 0.
            || s.iter().chain(t.iter()).any(|v| !v.is_finite())
        {
            return Err("像元尺寸或定位信息无效".into());
        }
        let grid = Grid {
            width,
            height,
            x: t[3] - t[0] * s[0],
            y: t[4] + t[1] * s[1],
            dx: s[0],
            dy: s[1],
        };
        let projection = projected
            .map(|code| crs::Projection::new(code, grid.clone()))
            .transpose()?;
        let grid = if let Some(proj) = &projection {
            proj.bounds()?
        } else {
            grid
        };
        if !(-360.000001..=360.000001).contains(&grid.x)
            || grid.y > 90.000001
            || grid.dx * width as f64 > 360.000001
            || grid.y - grid.dy * (height as f64) < -90.000001
        {
            return Err("栅格范围超出经纬度边界".into());
        }
        let nodata = if d.find_tag(Tag::GdalNodata)?.is_some() {
            Some(
                d.get_tag_ascii_string(Tag::GdalNodata)?
                    .trim_matches('\0')
                    .trim()
                    .parse::<f64>()?,
            )
        } else {
            None
        };
        let metadata = if d.find_tag(Tag::Unknown(42112))?.is_some() {
            Some(d.get_tag_ascii_string(Tag::Unknown(42112))?)
        } else {
            None
        };
        let transform = gdal_scale::Transform::read(path, metadata.as_deref())?;
        let chunk = d.chunk_dimensions();
        if chunk.0 == 0 || chunk.1 == 0 || width as u64 * chunk.1.min(height) as u64 > 4_194_304 {
            return Err("栅格分块过大，请先切分为较小的条带或瓦片".into());
        }
        let target = projection.as_ref().map(|_| (grid.clone(), false));
        Ok(Self {
            projection,
            decoder: d,
            grid,
            nodata,
            transform,
            chunk,
            band_y: None,
            buffer: Vec::new(),
            aligned: if target.is_some() {
                vec![f64::NAN; width as usize]
            } else {
                Vec::new()
            },
            target,
            aligned_y: None,
        })
    }

    fn align(&mut self, g: &Grid, method: &str, discrete: bool) -> Result<()> {
        if self.projection.is_some() && method == "strict" {
            return Err("SDMFLOW_CRS_ALIGNMENT: 投影栅格请选择最邻近或双线性对齐".into());
        }
        if self.grid == *g && self.projection.is_none() {
            return Ok(());
        }
        if method == "strict" {
            return Err("SDMFLOW_GRID_MISMATCH".into());
        }
        self.target = Some((g.clone(), !discrete && method == "bilinear"));
        self.aligned.resize(g.width as usize, f64::NAN);
        self.aligned_y = None;
        Ok(())
    }
    fn row(&mut self, y: u32) -> Result<&[f64]> {
        let Some((target, linear)) = self.target.clone() else {
            return self.source_row(y);
        };
        if self.aligned_y == Some(y) {
            return Ok(&self.aligned);
        }
        if self.projection.is_some() {
            self.projected_row(y, &target, linear)?;
            return Ok(&self.aligned);
        }
        let grid = self.grid.clone();
        let dy = (grid.y - (target.y - (y as f64 + 0.5) * target.dy)) / grid.dy;
        self.aligned.fill(f64::NAN);
        if (0. ..grid.height as f64).contains(&dy) {
            let ry = (dy - 0.5).clamp(0., grid.height as f64 - 1.);
            let y0 = if linear {
                ry.floor() as u32
            } else {
                dy.floor() as u32
            };
            let y1 = if linear { ry.ceil() as u32 } else { y0 };
            let fy = ry.fract();
            let top = self.source_row(y0)?.to_vec();
            let bottom = if y0 != y1 {
                Some(self.source_row(y1)?.to_vec())
            } else {
                None
            };
            for (col, out) in self.aligned.iter_mut().enumerate() {
                let dx = grid.column(target.x + (col as f64 + 0.5) * target.dx);
                if !(0. ..grid.width as f64).contains(&dx) {
                    continue;
                }
                if !linear {
                    *out = top[dx.floor() as usize];
                    continue;
                }
                let horizontal = |r: &[f64]| grid.horizontal(r, dx);
                *out = if let Some(row) = &bottom {
                    horizontal(&top) * (1. - fy) + horizontal(row) * fy
                } else {
                    horizontal(&top)
                };
            }
        }
        self.aligned_y = Some(y);
        Ok(&self.aligned)
    }
    fn source_row(&mut self, y: u32) -> Result<&[f64]> {
        let (cw, ch) = self.chunk;
        let stripe = y / ch;
        let w = self.grid.width;
        if self.band_y != Some(stripe) {
            let h = ch.min(self.grid.height - stripe * ch);
            self.buffer.resize((w * h) as usize, f64::NAN);
            let cols = w.div_ceil(cw);
            for col in 0..cols {
                let id = stripe * cols + col;
                let nw = cw.min(w - col * cw);
                let values = self.decoder.read_chunk(id)?;
                macro_rules! copy {
                    ($buf:expr,$nd:expr) => {{
                        let b = $buf;
                        if b.len() != (nw * h) as usize {
                            return Err("栅格块长度异常".into());
                        }
                        for (i, v) in b.into_iter().enumerate() {
                            let x = (i / nw as usize) * w as usize
                                + (col * cw) as usize
                                + i % nw as usize;
                            let f = v as f64;
                            self.buffer[x] = self.transform.value(f, $nd)?;
                        }
                    }};
                }
                match values {
                    DecodingResult::F32(v) => copy!(v, self.nodata.map(|x| x as f32 as f64)),
                    DecodingResult::F64(v) => copy!(v, self.nodata),
                    DecodingResult::I16(v) => copy!(v, self.nodata),
                    DecodingResult::I32(v) => copy!(v, self.nodata),
                    DecodingResult::U8(v) => copy!(v, self.nodata),
                    DecodingResult::U16(v) => copy!(v, self.nodata),
                    DecodingResult::U32(v) => copy!(v, self.nodata),
                    _ => return Err("不支持该栅格数据类型".into()),
                }
            }
            self.band_y = Some(stripe);
        }
        let start = ((y % ch) * w) as usize;
        Ok(&self.buffer[start..start + w as usize])
    }
}

fn cells(
    layers: &mut [Layer],
    g: &Grid,
    mut consume: impl FnMut(u32, &[f64]) -> Result<()>,
) -> Result<()> {
    let mut features = vec![0.; layers.len()];
    for y in 0..g.height {
        let rows = layers
            .iter_mut()
            .map(|l| l.row(y))
            .collect::<Result<Vec<_>>>()?;
        for x in 0..g.width {
            for (j, r) in rows.iter().enumerate() {
                features[j] = r[x as usize];
            }
            consume(y * g.width + x, &features)?;
        }
    }
    Ok(())
}

struct Sample {
    id: u32,
    label: f64,
    x: Vec<f64>,
    fold: usize,
    pred: f64,
}

fn occurrences(path: &Path, g: &Grid) -> Result<(String, BTreeMap<u32, usize>)> {
    if fs::metadata(path)?.len() > 16 * 1024 * 1024 {
        return Err("出现点表超过 16 MiB".into());
    }
    let mut rdr = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(path)?;
    let headers = rdr.headers()?.clone();
    let response_columns = headers
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            matches!(
                v.to_ascii_lowercase().as_str(),
                "presence"
                    | "presence_absence"
                    | "occurrencestatus"
                    | "response"
                    | "pa"
                    | "出现"
                    | "有无"
            )
        })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let column = |names: &[&str]| -> Result<usize> {
        let found: Vec<_> = headers
            .iter()
            .enumerate()
            .filter(|(_, v)| names.iter().any(|n| v.eq_ignore_ascii_case(n)))
            .collect();
        if found.len() != 1 {
            return Err(format!("请提供唯一的 {} 列", names[0]).into());
        }
        Ok(found[0].0)
    };
    let sp = column(&["species", "scientificname", "物种"])?;
    let x = column(&["longitude", "lon", "decimallongitude", "经度"])?;
    let y = column(&["latitude", "lat", "decimallatitude", "纬度"])?;
    let mut species = String::new();
    let mut ids = BTreeMap::new();
    for (i, line) in rdr.records().enumerate() {
        let r = line?;
        if response_columns.iter().any(|&k| {
            !matches!(
                r[k].to_ascii_lowercase().as_str(),
                "1" | "1.0" | "true" | "present" | "presence" | "出现" | "有"
            )
        }) {
            return Err(format!("第 {} 行未标为出现，当前版本仅支持出现点表", i + 2).into());
        }
        if r[sp].is_empty() || (!species.is_empty() && r[sp] != species) {
            return Err("每次只支持一个非空物种名".into());
        }
        if species.is_empty() {
            species = r[sp].to_owned()
        }
        let lon = r[x].parse::<f64>()?;
        if !g.accepts_longitude(lon) {
            return Err("SDMFLOW_LONGITUDE".into());
        }
        let col = g.column(lon).floor();
        let row = ((g.y - r[y].parse::<f64>()?) / g.dy).floor();
        if !(col >= 0. && col < g.width as f64 && row >= 0. && row < g.height as f64) {
            return Err(format!("第 {} 行位于栅格范围外", i + 2).into());
        }
        let id = row as u32 * g.width + col as u32;
        if ids.insert(id, i + 2).is_some() {
            return Err(format!("第 {} 行与已有出现点位于同一像元，请按像元去重", i + 2).into());
        }
    }
    if !(5..=25000).contains(&ids.len()) {
        return Err("需要 5 至 25000 个不同的出现像元".into());
    }
    Ok((species, ids))
}

fn random(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn sample(layers: &mut [Layer], g: &Grid, ids: &BTreeMap<u32, usize>) -> Result<Vec<Sample>> {
    let mut present = vec![];
    let mut bg = vec![];
    let mut seed = 42u64;
    let mut seen = 0;
    let cap = ids.len().max(10000);
    cells(layers, g, |id, x| {
        let valid = x.iter().all(|v| v.is_finite());
        let s = |label| Sample {
            id,
            label,
            x: x.to_vec(),
            fold: 0,
            pred: 0.,
        };
        if let Some(row) = ids.get(&id) {
            if !valid {
                return Err(format!("第 {row} 行落在无数据像元").into());
            }
            present.push(s(1.));
        } else if valid {
            seen += 1;
            if bg.len() < cap {
                bg.push(s(0.))
            } else {
                let k = (random(&mut seed) % seen) as usize;
                if k < cap {
                    bg[k] = s(0.)
                }
            }
        }
        Ok(())
    })?;
    if bg.len() < 5 {
        return Err("有效背景像元少于 5 个".into());
    }
    for group in [&mut present, &mut bg] {
        for i in (1..group.len()).rev() {
            let k = random(&mut seed) as usize % (i + 1);
            group.swap(i, k)
        }
        for (i, s) in group.iter_mut().enumerate() {
            s.fold = i % 5;
        }
    }
    present.extend(bg);
    Ok(present)
}

struct Fit {
    model: GlmModel,
    mean: Vec<f64>,
    sd: Vec<f64>,
}
impl Fit {
    fn predict(&self, x: &[f64]) -> f64 {
        let mut z = self.model.intercept;
        for (j, &v) in x.iter().enumerate() {
            z += self.model.coefficients[j] * (v - self.mean[j]) / self.sd[j]
        }
        1. / (1. + (-z).exp())
    }
}

fn fit(s: &[Sample], names: &[String], holdout: Option<usize>) -> Result<Fit> {
    let train = s
        .iter()
        .filter(|r| Some(r.fold) != holdout)
        .collect::<Vec<_>>();
    let n = train.len() as f64;
    let np = train.iter().map(|s| s.label).sum::<f64>();
    let mut mean = vec![0.; names.len()];
    let mut sd = mean.clone();
    for j in 0..names.len() {
        mean[j] = train.iter().map(|r| r.x[j]).sum::<f64>() / n;
        sd[j] = (train
            .iter()
            .map(|r| (r.x[j] - mean[j]).powi(2))
            .sum::<f64>()
            / n)
            .sqrt();
        if !sd[j].is_finite() || sd[j] <= 1e-12 {
            return Err(format!("训练集中变量 {} 缺少有效变异", names[j]).into());
        }
    }
    let data = TrainingData {
        features: train
            .iter()
            .map(|r| {
                r.x.iter()
                    .enumerate()
                    .map(|(j, v)| (v - mean[j]) / sd[j])
                    .collect()
            })
            .collect(),
        labels: train.iter().map(|r| r.label).collect(),
        weights: Some(
            train
                .iter()
                .map(|r| 0.5 * n / if r.label == 1. { np } else { n - np })
                .collect(),
        ),
        variable_names: names.to_vec(),
        fold_ids: None,
    };
    let cfg = GlmConfig {
        alpha: 1.,
        ..Default::default()
    };
    let mut model = GlmModel::new(&cfg);
    model.train(&data)?;
    let mut restored = GlmModel::new(&cfg);
    restored.load(&model.save()?)?;
    let check = restored.predict(&data.features)?;
    let fit = Fit {
        model: restored,
        mean,
        sd,
    };
    if train
        .iter()
        .zip(check.probability)
        .any(|(r, p)| !p.is_finite() || (fit.predict(&r.x) - p).abs() > 1e-9)
    {
        return Err("模型重载检查失败".into());
    }
    Ok(fit)
}
fn checksum(p: &Path) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut File::open(p)?, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}

pub fn run(csv: &Path, paths: &[PathBuf], out: &Path) -> Result<Summary> {
    if out.try_exists()? {
        return Err("请使用新的结果目录，已有文件不会覆盖".into());
    }
    if paths.is_empty() || paths.len() > 24 {
        return Err("请选择 1 至 24 个 GeoTIFF 文件".into());
    }
    let mut layers = paths
        .iter()
        .map(|p| Layer::open(p))
        .collect::<Result<Vec<_>>>()?;
    let g = layers[0].grid.clone();
    if layers.iter().any(|l| l.grid != g) {
        return Err("各环境层的范围、分辨率或像元位置不一致".into());
    }
    if layers
        .iter()
        .map(|l| g.width as u64 * l.chunk.1.min(g.height) as u64 * 8)
        .sum::<u64>()
        > 192 * 1024 * 1024
    {
        return Err("栅格条带缓冲超过 192 MiB，请改用更小分块".into());
    }
    let names = paths
        .iter()
        .map(|p| {
            p.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        })
        .collect::<Vec<_>>();
    for (i, n) in names.iter().enumerate() {
        if n.is_empty() || n.starts_with(['=', '+', '-', '@']) || names[..i].contains(n) {
            return Err("环境变量文件名重复或无效".into());
        }
    }
    let (species, ids) = occurrences(csv, &g)?;
    let hashes = std::iter::once(csv)
        .chain(paths.iter().map(|p| p.as_path()))
        .map(checksum)
        .collect::<Result<Vec<_>>>()?;
    let mut samples = sample(&mut layers, &g, &ids)?;
    for fold in 0..5 {
        let f = fit(&samples, &names, Some(fold))?;
        for row in samples.iter_mut().filter(|s| s.fold == fold) {
            row.pred = f.predict(&row.x);
        }
    }
    let labels = samples.iter().map(|s| s.label).collect::<Vec<_>>();
    let preds = samples.iter().map(|s| s.pred).collect::<Vec<_>>();
    let metrics = compute_metrics(&labels, &preds, 0.5);
    let f = fit(&samples, &names, None)?;
    let step = (g.width.div_ceil(480)).max(g.height.div_ceil(256));
    let width = g.width.div_ceil(step) as usize;
    let height = g.height.div_ceil(step) as usize;
    let mut preview = vec![0xedefee; width * height];
    let dir = out.with_file_name(format!(
        ".sdmflow-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&dir)?;
    let write = || -> Result<Summary> {
        let mut w = csv::Writer::from_path(dir.join("samples.csv"))?;
        let mut header = vec![
            "pixel_id",
            "source_row",
            "longitude",
            "latitude",
            "presence",
            "fold",
            "held_out_score",
        ];
        header.extend(names.iter().map(String::as_str));
        w.write_record(header)?;
        for s in &samples {
            let x = longitude(g.x + (s.id % g.width) as f64 * g.dx + 0.5 * g.dx);
            let y = g.y - (s.id / g.width) as f64 * g.dy - 0.5 * g.dy;
            let mut r = vec![
                s.id.to_string(),
                ids.get(&s.id).map(usize::to_string).unwrap_or_default(),
                x.to_string(),
                y.to_string(),
                s.label.to_string(),
                (s.fold + 1).to_string(),
                s.pred.to_string(),
            ];
            r.extend(s.x.iter().map(f64::to_string));
            w.write_record(r)?;
        }
        w.flush()?;
        let mut file = BufWriter::new(File::create(dir.join("probability.tif"))?);
        let mut enc = TiffEncoder::new(&mut file)?;
        let mut img = enc.new_image::<Gray32Float>(g.width, g.height)?;
        img.rows_per_strip(1)?;
        let d = img.encoder();
        d.write_tag(Tag::ModelPixelScaleTag, &[g.dx, g.dy, 0.][..])?;
        d.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., g.x, g.y, 0.][..])?;
        d.write_tag(
            Tag::GeoKeyDirectoryTag,
            &[
                1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
            ][..],
        )?;
        d.write_tag(Tag::GdalNodata, "-9999")?;
        let mut row = Vec::with_capacity(g.width as usize);
        cells(&mut layers, &g, |id, v| {
            let x = id % g.width;
            let y = id / g.width;
            let score = if v.iter().all(|x| x.is_finite()) {
                f.predict(v) as f32
            } else {
                -9999.
            };
            if !score.is_finite() {
                return Err("模型预测出现非有限数".into());
            }
            if x % step == 0 && y % step == 0 && score >= 0. {
                let color = |lo: f32, hi: f32| (lo + (hi - lo) * score) as u32;
                preview[(y / step) as usize * width + (x / step) as usize] =
                    color(247., 6.) << 16 | color(239., 102.) << 8 | color(197., 94.);
            }
            row.push(score);
            if x == g.width - 1 {
                img.write_strip(&row)?;
                row.clear();
            }
            Ok(())
        })?;
        img.finish()?;
        file.flush()?;
        let doc = json!({"version":1,"species":species,"fit":f.model,"mean":f.mean,"sd":f.sd,
            "validation":"stratified 5-fold pooled out-of-fold","weights":"equal class totals","seed":42,
            "response":"presence versus background, not calibrated occurrence probability",
            "metrics":metrics,"presences":ids.len(),"background":samples.len()-ids.len(),
            "input_sha256_csv_then_predictors":hashes,"tiff_sha256":checksum(&dir.join("probability.tif"))?,
            "samples_sha256":checksum(&dir.join("samples.csv"))?});
        fs::write(dir.join("model.json"), serde_json::to_vec_pretty(&doc)?)?;
        Ok(Summary {
            presences: ids.len(),
            background: samples.len() - ids.len(),
            metrics: [
                ("AUCroc".into(), Some(metrics.auc)),
                ("TSS".into(), Some(metrics.tss)),
            ]
            .into_iter()
            .collect(),
            width,
            height,
            preview,
        })
    };
    let result = write().and_then(|summary| {
        fs::rename(&dir, out)?;
        Ok(summary)
    });
    if result.is_err() {
        for name in ["samples.csv", "probability.tif", "model.json"] {
            let _ = fs::remove_file(dir.join(name));
        }
        let _ = fs::remove_dir(&dir);
    }
    result
}

#[cfg(test)]
mod seam_tests {
    use super::*;
    #[test]
    fn periodic_bilinear_interpolation_wraps_only_a_full_revolution() {
        let mut g = Grid {
            width: 4,
            height: 2,
            x: 0.,
            y: 2.,
            dx: 90.,
            dy: 1.,
        };
        let row = [3., 4., 6., 9.];
        assert_eq!(g.horizontal(&row, 0.), 6.);
        assert_eq!(g.horizontal(&row, 3.75), 7.5);
        assert!(g.horizontal(&[3., 4., 6., f64::NAN], 0.).is_nan());
        assert_eq!(g.column(-90.), 3.);
        g.dx = 1.;
        assert_eq!(g.horizontal(&row, 0.), 3.);
        assert_eq!(g.horizontal(&row, 3.75), 9.);
        assert!(!g.accepts_longitude(225.));
    }
}
