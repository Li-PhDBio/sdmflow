//! Thin presences before drawing background. Counted axes use either the
//! complete, masked training landscape or an explicitly supplied table range.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    pub variable: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default)]
    pub origin: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bins: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
}

pub(super) fn is_first(s: &str) -> bool {
    s == "first"
}

pub(super) fn validate(p: &Project) -> Result<()> {
    if !matches!(p.env_keep.as_str(), "first" | "seeded")
        || p.env_filter.is_empty() && !is_first(&p.env_keep)
        || p.env_seed
            .is_some_and(|seed| seed == 0 || is_first(&p.env_keep))
    {
        return Err(
            "SDMFLOW_ENV_BIN_KEEP: 保留方式仅支持 first 或 seeded。按种子保留需要分箱轴，仅 seeded 可指定正整数种子".into(),
        );
    }
    if p.env_filter.is_empty() {
        return Ok(());
    }
    if !p.binary() || p.env_filter.len() > 24 {
        return Err("SDMFLOW_ENV_BIN: 仅支持二元或出现响应，最多 24 个分箱轴".into());
    }
    let mut seen = HashSet::new();
    for a in &p.env_filter {
        if a.variable.trim().is_empty()
            || p.categorical.contains(&a.variable)
            || !seen.insert(&a.variable)
        {
            return Err(format!("SDMFLOW_ENV_BIN: {} 必须是唯一的连续变量", a.variable).into());
        }
        let valid = match (a.width, a.bins) {
            (Some(w), None) => w.is_finite() && w > 0. && a.origin.is_finite() && a.range.is_none(),
            (None, Some(1..=10000)) if a.origin == 0. => match (p.layers.is_empty(), a.range) {
                (true, Some([min, max])) => min.is_finite() && max.is_finite() && min < max,
                (false, None) => true,
                _ => false,
            },
            _ => false,
        };
        if !valid {
            return Err(format!("SDMFLOW_ENV_BIN: {} 请选择正组距和有限起点，或 1 到 10000 个等宽箱。按箱数时表格须给递增范围，栅格不接受手填范围",a.variable).into());
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct Scale {
    variable: String,
    #[serde(skip)]
    column: usize,
    origin: f64,
    width: f64,
    bins: Option<usize>,
    range: Option<[f64; 2]>,
    boundaries: Vec<f64>,
}

impl Scale {
    fn new(a: &Axis, column: usize, domain: [f64; 2]) -> Result<Self> {
        let mut out = Self {
            variable: a.variable.clone(),
            column,
            origin: a.origin,
            width: a.width.unwrap_or_default(),
            bins: a.bins,
            range: None,
            boundaries: Vec::new(),
        };
        let Some(n) = a.bins else { return Ok(out) };
        let [lo, hi] = a.range.unwrap_or(domain);
        let width = (hi - lo) / n as f64;
        if !width.is_finite() || width <= 0. {
            return Err(format!("SDMFLOW_ENV_BIN_RANGE: {} 无有效跨度", a.variable).into());
        }
        out.width = width;
        out.origin = lo;
        out.range = Some([lo, hi]);
        out.boundaries = (0..n).map(|i| lo + width * i as f64).collect();
        out.boundaries.push(hi);
        if out.boundaries.windows(2).any(|b| b[0] >= b[1]) {
            return Err(
                format!("SDMFLOW_ENV_BIN_RANGE: {} 边界重叠，请减少箱数", a.variable).into(),
            );
        }
        Ok(out)
    }
    fn classify(&self, x: f64, source: usize) -> Result<i64> {
        if let Some([lo, hi]) = self.range {
            if !(lo..=hi).contains(&x) {
                return Err(format!(
                    "SDMFLOW_ENV_BIN_RANGE: 第 {source} 行 {} 超出声明范围 [{lo},{hi}]",
                    self.variable
                )
                .into());
            }
            // Internal boundaries belong to the upper bin, the maximum to the final bin.
            let n = self.boundaries.len() - 1;
            return Ok((self.boundaries.partition_point(|b| *b <= x).min(n) - 1) as i64);
        }
        let index = ((x - self.origin) / self.width).floor();
        if !index.is_finite() || index.abs() >= 2f64.powi(53) {
            return Err(format!(
                "SDMFLOW_ENV_BIN_RANGE: 第 {source} 行 {} 的分箱编号超出范围",
                self.variable
            )
            .into());
        }
        Ok(index as i64)
    }
    fn bound(&self, index: i64) -> f64 {
        if self.bins.is_some() {
            self.boundaries[index as usize]
        } else {
            self.origin + self.width * index as f64
        }
    }
}

#[derive(Default)]
pub(super) struct Audit {
    axes: Vec<Scale>,
    valid_cells: Option<u64>,
    rows_before: usize,
    mask_applied: bool,
    seed: Option<u64>,
    lines: Vec<Decision>,
    kept: usize,
}

struct Decision {
    source: usize,
    pixel: Option<u32>,
    bins: Vec<i64>,
    representative: usize,
}

impl Audit {
    pub(super) fn write(&self, dir: &Path) -> Result<()> {
        if self.axes.is_empty() {
            return Ok(());
        }
        let counted = self.axes.iter().any(|a| a.bins.is_some());
        let domain = if !counted {
            "fixed_width"
        } else if self.valid_cells.is_some() {
            "masked_complete_cells"
        } else {
            "explicit_range"
        };
        let metadata = json!({
            "domain":domain,"valid_cells":self.valid_cells,"axes":self.axes,"mask_applied":self.mask_applied,
            "rows_before":self.rows_before,"rows_after":self.rows_before-self.lines.len()+self.kept,
            "presences_before":self.lines.len(),"presences_after":self.kept,"removed":self.lines.len()-self.kept,
            "keep":if self.seed.is_some(){"seeded"}else{"first"},"seed":self.seed,
            "selection":if self.seed.is_some(){"minimum_splitmix64_seed_xor_source_row"}else{"minimum_source_row"},
            "intervals":"[lower,upper); counted final bin includes maximum",
            "stage":"after_spatial_thinning_before_background","ledger":"environment_bins.csv"
        });
        fs::write(
            dir.join("environment_bins.json"),
            serde_json::to_vec_pretty(&metadata)?,
        )?;
        let mut w = csv::Writer::from_path(dir.join("environment_bins.csv"))?;
        let mut header = vec![
            "source_row".to_owned(),
            "pixel_id".into(),
            "action".into(),
            "representative_row".into(),
        ];
        for kind in ["bin", "lower", "upper"] {
            header.extend((1..=self.axes.len()).map(|i| format!("{kind}_{i}")));
        }
        w.write_record(header)?;
        for d in &self.lines {
            let action = if d.representative == d.source {
                "kept"
            } else {
                "removed"
            };
            let mut record = vec![
                d.source.to_string(),
                d.pixel.map(|v| v.to_string()).unwrap_or_default(),
                action.into(),
                d.representative.to_string(),
            ];
            record.extend(d.bins.iter().map(ToString::to_string));
            for offset in [0, 1] {
                record.extend(
                    self.axes
                        .iter()
                        .zip(&d.bins)
                        .map(|(a, i)| a.bound(i + offset).to_string()),
                );
            }
            w.write_record(record)?;
        }
        w.flush()?;
        Ok(())
    }
}

// Rank source identifiers independently. The order of raster reads, hash-map
// iteration and unrelated bins cannot change the draw in a given bin.
fn rank(seed: Option<u64>, source: usize) -> u64 {
    let Some(seed) = seed else {
        return source as u64;
    };
    let mut x = (seed ^ source as u64).wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn positions(p: &Project, names: &[String]) -> Result<Vec<usize>> {
    p.env_filter
        .iter()
        .map(|a| {
            names.iter().position(|n| n == &a.variable).ok_or_else(|| {
                format!("SDMFLOW_ENV_BIN_COLUMN: 找不到环境预测变量 {}", a.variable).into()
            })
        })
        .collect()
}

fn filter(
    p: &Project,
    mut report: Audit,
    rows: &mut Vec<Record>,
    dropped: &mut Vec<(usize, &'static str)>,
    progress: &Progress,
) -> Result<Audit> {
    report.seed = (!is_first(&p.env_keep)).then_some(p.env_seed.unwrap_or(p.seed));
    report.rows_before = rows.len();
    report.mask_applied = p.mask.is_some();
    let mut best = HashMap::<Vec<i64>, (u64, usize)>::new();
    for (i, row) in rows.iter().enumerate() {
        if i % 512 == 0 {
            progress.check()?;
        }
        if row.y != 1. {
            continue;
        }
        let source = row.source.ok_or("SDMFLOW_ENV_BIN_SOURCE")?;
        let bins = report
            .axes
            .iter()
            .map(|a| a.classify(row.x[a.column], source))
            .collect::<Result<Vec<_>>>()?;
        let score = (rank(report.seed, source), source);
        let win = best.entry(bins.clone()).or_insert(score);
        *win = (*win).min(score);
        report.lines.push(Decision {
            source,
            pixel: (!p.layers.is_empty()).then_some(row.id),
            bins,
            representative: source,
        });
    }
    report.kept = best.len();
    report.lines.sort_unstable_by_key(|d| d.source);
    let mut remove = HashSet::new();
    for d in &mut report.lines {
        d.representative = best[&d.bins].1;
        if d.representative != d.source {
            remove.insert(d.source);
            dropped.push((d.source, "environment_bin"));
        }
    }
    rows.retain(|r| !r.source.is_some_and(|s| remove.contains(&s)));
    Ok(report)
}

pub(super) fn table(
    p: &Project,
    rows: &mut Vec<Record>,
    dropped: &mut Vec<(usize, &'static str)>,
    progress: &Progress,
) -> Result<Audit> {
    if p.env_filter.is_empty() {
        return Ok(Audit::default());
    }
    let cols = positions(p, &p.table_columns)?;
    let axes = p
        .env_filter
        .iter()
        .zip(cols)
        .map(|(a, col)| Scale::new(a, col, [0., 0.]))
        .collect::<Result<_>>()?;
    filter(
        p,
        Audit {
            axes,
            ..Default::default()
        },
        rows,
        dropped,
        progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn raster(
    p: &Project,
    names: &[String],
    grid: &Grid,
    layers: &mut [Layer],
    mask: &mut Option<Layer>,
    rows: &mut Vec<Record>,
    dropped: &mut Vec<(usize, &'static str)>,
    progress: &Progress,
) -> Result<Audit> {
    if p.env_filter.is_empty() {
        return Ok(Audit::default());
    }
    let cols = positions(p, names)?;
    let mut ranges = vec![[f64::INFINITY, f64::NEG_INFINITY]; cols.len()];
    let mut audit = Audit::default();
    if p.env_filter.iter().any(|a| a.bins.is_some()) {
        progress.step("按可达区和全部有效环境图层计算分箱边界")?;
        let mut count = 0u64;
        cells(layers, grid, |id, x| {
            let col = (id % grid.width) as usize;
            if col == 0 {
                progress.check()?;
            }
            if x.iter().any(|v| !v.is_finite()) {
                return Ok(());
            }
            if let Some(m) = mask.as_mut() {
                let keep = m.row(id / grid.width)?[col];
                if !keep.is_finite() || keep <= 0. {
                    return Ok(());
                }
            }
            for (range, &index) in ranges.iter_mut().zip(&cols) {
                range[0] = range[0].min(x[index]);
                range[1] = range[1].max(x[index]);
            }
            count += 1;
            Ok(())
        })?;
        audit.valid_cells = Some(count);
    }
    audit.axes = p
        .env_filter
        .iter()
        .zip(cols)
        .zip(ranges)
        .map(|((a, col), range)| Scale::new(a, col, range))
        .collect::<Result<_>>()?;
    filter(p, audit, rows, dropped, progress)
}
