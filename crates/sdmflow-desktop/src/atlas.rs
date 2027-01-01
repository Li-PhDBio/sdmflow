use crate::{Grid, Layer, Result};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Probability,
    Change,
    OrdinalChange,
    NumericChange,
    UnknownChange,
    Binary,
    Continuous,
}
impl Kind {
    pub fn for_path(path: &Path) -> Self {
        match path.file_stem().and_then(|v| v.to_str()).unwrap_or("") {
            "change" => change_basis(path).unwrap_or(Self::UnknownChange),
            t if t.starts_with("binary_") || t.contains("_binary_") => Self::Binary,
            t if t.starts_with("filtered_") || t.contains("_filtered_") => Self::Probability,
            "binary" => Self::Binary,
            t if t.ends_with("_binary") => Self::Binary,
            "probability" | "committee" | "frequency" | "filtered" | "SRE" => Self::Probability,
            _ => Self::Continuous,
        }
    }

    fn change_labels(self) -> Option<[&'static str; 4]> {
        match self {
            Self::Change => Some(["丧失", "持续适生", "持续不适生", "新增"]),
            Self::NumericChange => Some(["数值下降", "非零持平", "零持平", "数值上升"]),
            Self::OrdinalChange => Some(["等级下降", "非零持平", "零持平", "等级上升"]),
            _ => None,
        }
    }

    pub fn label(self, value: f64) -> Option<&'static str> {
        if !(-2. ..=1.).contains(&value) || value.fract() != 0. {
            return None;
        }
        Some(self.change_labels()?[(value + 2.) as usize])
    }
}

// An older archive without a basis can show its codes, but not an inferred meaning.
fn change_basis(path: &Path) -> Option<Kind> {
    let info = path.with_file_name("range.json");
    let meta = info.symlink_metadata().ok()?;
    if linked(&meta) || !meta.is_file() || meta.len() > 1_048_576 {
        return None;
    }
    let range: serde_json::Value = serde_json::from_slice(&fs::read(info).ok()?).ok()?;
    match range["basis"].as_str()? {
        "binary_occupancy" => Some(Kind::Change),
        "numeric_change" => Some(Kind::NumericChange),
        "ordinal_grade" => Some(Kind::OrdinalChange),
        _ => None,
    }
}
#[derive(Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
}
#[derive(Default, Debug)]
pub struct Atlas {
    pub entries: Vec<Entry>,
}
#[derive(Deserialize)]
struct Layers {
    outputs: Vec<String>,
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x0400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}
impl Atlas {
    pub fn scan(root: &Path) -> Result<Self> {
        let mut result = Self::default();
        let mut pending = vec![(root.to_owned(), 0)];
        let mut dirs = 0;
        while let Some((dir, depth)) = pending.pop() {
            dirs += 1;
            if dirs > 12000 {
                return Err("SDMFLOW_MAP_DIRECTORY_LIMIT".into());
            }
            let file = dir.join("layers.json");
            if let Ok(meta) = file.symlink_metadata() {
                if linked(&meta) || !meta.is_file() || meta.len() > 1_048_576 {
                    return Err("SDMFLOW_MAP_INDEX".into());
                }
                let index: Layers = serde_json::from_slice(&fs::read(file)?)?;
                let prefix = dir
                    .strip_prefix(root)?
                    .iter()
                    .map(|part| part.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(" / ");
                for output in index.outputs {
                    if output.is_empty()
                        || output.len() > 180
                        || !output
                            .bytes()
                            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_' || ch == b'-')
                    {
                        return Err("SDMFLOW_BAD_LAYER_NAME".into());
                    }
                    let path = dir.join(format!("{output}.tif"));
                    let metadata = path.symlink_metadata()?;
                    if linked(&metadata) || !metadata.is_file() {
                        return Err("SDMFLOW_MAP_INVALID".into());
                    }
                    if result.entries.len() >= 50000 {
                        return Err("SDMFLOW_MAP_COUNT_LIMIT".into());
                    }
                    result.entries.push(Entry {
                        name: if prefix.is_empty() {
                            output
                        } else {
                            format!("{prefix} / {output}")
                        },
                        kind: Kind::for_path(&path),
                        path,
                    });
                }
                continue;
            }
            if depth >= 10 {
                continue;
            }
            for item in fs::read_dir(&dir)? {
                let item = item?;
                let name = item.file_name();
                let name = name.to_string_lossy();
                if name.starts_with('.') || matches!(&*name, "folds" | "Maxent" | "ThirdParty") {
                    continue;
                }
                let m = item.path().symlink_metadata()?;
                if m.is_dir() && !linked(&m) {
                    pending.push((item.path(), depth + 1));
                }
            }
        }
        // 只对已发现的图层重新排序，不把索引中的字符串用作文件路径。
        let index = root.join("ensembles/index.json");
        let primary = if index
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && !linked(&m) && m.len() < 64 * 1024 * 1024)
        {
            let doc: serde_json::Value = serde_json::from_slice(&fs::read(index)?)?;
            doc["primary"].as_str().map(|s| format!("ensembles/{}", s))
        } else if root.join("members.json").is_file()
            && root.join("current/frequency.tif").is_file()
        {
            let doc = crate::project::archive_member_method(root)?;
            (doc == "EMfreq").then(|| "current/frequency.tif".to_owned())
        } else {
            None
        };
        result.entries.sort_by_cached_key(|e| {
            let chosen = primary
                .as_ref()
                .is_some_and(|key| e.path.strip_prefix(root).is_ok_and(|v| v == Path::new(key)));
            let path = if e.name.starts_with("current / ") {
                0
            } else if e.name.contains(" / current / ") {
                1
            } else {
                2
            };
            let priority = match e.path.file_stem().and_then(|s| s.to_str()) {
                Some("probability" | "prediction") => 0,
                Some("change") => 1,
                Some("binary") => 2,
                _ => 3,
            };
            (!chosen, path, priority, e.name.clone())
        });
        Ok(result)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Viewport {
    pub zoom: f64,
    left: f64,
    top: f64,
}
impl Default for Viewport {
    fn default() -> Self {
        Self {
            zoom: 1.,
            left: 0.,
            top: 0.,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    pub lon: f64,
    pub lat: f64,
    pub row: usize,
    pub col: usize,
    pub value: Option<f64>,
}
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub kind: Kind,
    cols: Vec<usize>,
    rows: Vec<usize>,
    values: Vec<f64>,
    grid: Grid,
}
impl Frame {
    pub fn legend(&self) -> String {
        if let Some([red, green, beige, gold]) = self.kind.change_labels() {
            return format!("红  {red}    绿  {green}    米色  {beige}    黄  {gold}");
        }
        if self.kind == Kind::UnknownChange {
            return "红  −2    绿  −1    米色  0    黄  1（变化依据未知）".into();
        }
        if self.kind == Kind::Binary {
            return "浅黄  0      深绿  1".into();
        }
        match (self.min, self.max) {
            (Some(lo), Some(hi)) => {
                format!("浅黄  {lo:.4}         深绿  {hi:.4}     /     灰色为无数据")
            }
            _ => "窗口中没有有效像元".into(),
        }
    }

    pub fn probe(&self, x: usize, y: usize) -> Option<Probe> {
        let col = *self.cols.get(x)?;
        let row = *self.rows.get(y)?;
        let value = self.values[y * self.width + x];
        Some(Probe {
            lon: crate::longitude(self.grid.x + (col as f64 + 0.5) * self.grid.dx),
            lat: self.grid.y - (row as f64 + 0.5) * self.grid.dy,
            row,
            col,
            value: value.is_finite().then_some(value),
        })
    }
    pub fn shape(&self) -> (u32, u32) {
        (self.grid.width, self.grid.height)
    }
}
impl Viewport {
    fn clamp(&mut self) {
        self.left = self.left.clamp(0., 1. - 1. / self.zoom);
        self.top = self.top.clamp(0., 1. - 1. / self.zoom);
    }
    pub fn zoom_at(&mut self, scale: f64, x: f64, y: f64) {
        if !scale.is_finite() || !x.is_finite() || !y.is_finite() {
            return;
        }
        let old = self.zoom;
        self.zoom = (self.zoom * scale).clamp(1., 1024.);
        self.left += x.clamp(0., 1.) * (old.recip() - self.zoom.recip());
        self.top += y.clamp(0., 1.) * (old.recip() - self.zoom.recip());
        self.clamp();
    }
    pub fn pan(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        self.left += x / self.zoom;
        self.top += y / self.zoom;
        self.clamp()
    }
    pub fn read(&self, path: &Path, w: usize, h: usize) -> Result<Frame> {
        if w == 0
            || h == 0
            || w.saturating_mul(h) > 2_000_000
            || !(1. ..=1024.).contains(&self.zoom)
        {
            return Err("SDMFLOW_MAP_SIZE".into());
        }
        let mut layer = Layer::open(path)?;
        let grid = layer.grid.clone();
        let ratio = grid.dx * grid.width as f64 / (grid.dy * grid.height as f64);
        let width = w.min((h as f64 * ratio).round() as usize).max(1);
        let height = h.min((w as f64 / ratio).round() as usize).max(1);
        let indices = |len: usize, start: f64, source: u32| {
            (0..len)
                .map(|i| {
                    (((start + (i as f64 + 0.5) / len as f64 / self.zoom) * source as f64).floor()
                        as usize)
                        .min(source as usize - 1)
                })
                .collect::<Vec<_>>()
        };
        let cols = indices(width, self.left, grid.width);
        let rows = indices(height, self.top, grid.height);
        let mut values = Vec::<f64>::with_capacity(width * height);
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for (i, &y) in rows.iter().enumerate() {
            if i > 0 && y == rows[i - 1] {
                values.extend_from_within(values.len() - width..);
                continue;
            }
            let row = layer.row(y as u32)?;
            for &x in &cols {
                let v = row[x];
                if v.is_finite() {
                    min = min.min(v);
                    max = max.max(v);
                }
                values.push(v);
            }
        }
        let kind = Kind::for_path(path);
        let change = matches!(
            kind,
            Kind::Change | Kind::OrdinalChange | Kind::NumericChange | Kind::UnknownChange
        );
        let pixels = values
            .iter()
            .map(|&v| {
                if !v.is_finite() {
                    return 0xe1e5e6;
                }
                if change {
                    return match v {
                        -2. => 0xc35837,
                        -1. => 0x0c6255,
                        0. => 0xe9ddc8,
                        1. => 0xd4ae35,
                        _ => 0x9a84a1,
                    };
                }
                if kind == Kind::Binary {
                    return if v >= 0.5 { 0x135e58 } else { 0xf7e9cc };
                }
                let t = if kind == Kind::Probability {
                    v.clamp(0., 1.)
                } else if min == max {
                    0.5
                } else {
                    (v - min) / (max - min)
                };
                let tone = |lo: f64, hi: f64| (lo + t * (hi - lo)).round() as u32;
                tone(247., 6.) << 16 | tone(239., 102.) << 8 | tone(197., 94.)
            })
            .collect();
        let (a, b) = if matches!(kind, Kind::Binary | Kind::Probability) {
            (0., 1.)
        } else {
            (min, max)
        };
        Ok(Frame {
            width,
            height,
            pixels,
            kind,
            cols,
            rows,
            values,
            grid,
            min: a.is_finite().then_some(a),
            max: b.is_finite().then_some(b),
        })
    }
}
