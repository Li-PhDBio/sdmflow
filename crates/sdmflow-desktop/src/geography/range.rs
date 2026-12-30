use super::*;
use sdmflow_engine::geometry::variogram;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Options {
    source: String,
    column: Option<String>,
    variables: Vec<String>,
    sample_size: usize,
    bins: usize,
    max_lag_km: Option<f64>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            source: "environment".into(),
            column: None,
            variables: Vec::new(),
            sample_size: 512,
            bins: 12,
            max_lag_km: None,
        }
    }
}

struct Reservoir {
    limit: usize,
    seed: u64,
    eligible: usize,
    coords: Vec<Point>,
    data: Vec<Vec<f64>>,
}

impl Reservoir {
    fn consider(&mut self, p: Point, values: impl FnOnce() -> Vec<f64>) {
        self.eligible += 1;
        if self.data.len() < self.limit {
            self.coords.push(p);
            self.data.push(values());
            return;
        }
        let i = (crate::random(&mut self.seed) % self.eligible as u64) as usize;
        if i < self.limit {
            self.coords[i] = p;
            self.data[i] = values();
        }
    }
}

fn variables(p: &Project, all: &[String], cfg: &Options) -> Result<Vec<String>> {
    let selected = if cfg.variables.is_empty() {
        all.iter()
            .filter(|v| !p.categorical.contains(v))
            .cloned()
            .collect::<Vec<_>>()
    } else {
        cfg.variables.clone()
    };
    if selected.is_empty()
        || selected.len() > 24
        || selected.iter().collect::<HashSet<_>>().len() != selected.len()
        || selected
            .iter()
            .any(|v| !all.contains(v) || p.categorical.contains(v))
    {
        return Err("SDMFLOW_RANGE_VARIABLES: 请选择 1 至 24 个存在且不重复的连续变量".into());
    }
    Ok(selected)
}

fn raster(
    p: &Project,
    cfg: &Options,
    pool: &mut Reservoir,
    progress: &Progress,
) -> Result<Vec<String>> {
    let mut land = Landscape::open(p)?;
    let names = variables(p, &land.names, cfg)?;
    let cols: Vec<_> = names
        .iter()
        .filter_map(|s| land.names.iter().position(|n| n == s))
        .collect();
    let g = land.grid.clone();
    for y in 0..g.height {
        check(progress)?;
        let band = land.row(y)?;
        for x in 0..g.width as usize {
            if band.valid(x) {
                pool.consider(centre(&g, x, y), || {
                    cols.iter().map(|&i| band.layers[i][x]).collect()
                });
            }
        }
    }
    Ok(names)
}

fn table(
    p: &Project,
    cfg: &Options,
    pool: &mut Reservoir,
    progress: &Progress,
) -> Result<Vec<String>> {
    let sites = Sites::open(&p.observations, None, progress)?;
    let headers = &sites.headers;
    let names = match cfg.source.as_str() {
        "environment" => variables(p, &p.table_columns, cfg)?,
        "response" | "residual" => {
            let keys = if let Some(c) = cfg.column.as_ref() {
                vec![c.as_str()]
            } else if cfg.source == "response" {
                RESPONSE.to_vec()
            } else {
                vec!["residual", "residuals", "残差"]
            };
            vec![headers[required(headers, &keys)?].trim().to_string()]
        }
        _ => return Err("SDMFLOW_RANGE_SOURCE".into()),
    };
    let cols = names
        .iter()
        .map(|s| required(headers, &[s]))
        .collect::<Result<Vec<_>>>()?;
    let mut seen = HashSet::new();
    for (i, r) in sites.data.iter().enumerate() {
        if i % 512 == 0 {
            check(progress)?;
        }
        let mut values = Vec::with_capacity(cols.len());
        for &c in &cols {
            let text = r.fields[c].trim();
            let value = if cfg.source == "response" {
                response(text)?
            } else if text.is_empty() || text.eq_ignore_ascii_case("NA") {
                None
            } else {
                Some(
                    text.parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| {
                            format!("SDMFLOW_RANGE_NUMBER: 第 {} 行 {} 无效", i + 2, &headers[c])
                        })?,
                )
            };
            if let Some(v) = value {
                values.push(v);
            }
        }
        if values.len() != cols.len() {
            continue;
        }
        let bits = |v: f64| if v == 0. { 0 } else { v.to_bits() };
        if !seen.insert((bits(r.point.lon), bits(r.point.lat))) {
            return Err(
                "SDMFLOW_RANGE_DUPLICATE: 存在重复地理位置，请先按研究设计整合同址记录".into(),
            );
        }
        pool.consider(r.point, || values);
    }
    Ok(names)
}

pub fn spatial_range(p: &Project, options: &Value, progress: &Progress) -> Result<Value> {
    check(progress)?;
    let cfg: Options = serde_json::from_value(options.clone())
        .map_err(|e| format!("SDMFLOW_RANGE_OPTIONS: {e}"))?;
    if !(1..=variogram::MAX_SAMPLES).contains(&cfg.sample_size)
        || !(6..=32).contains(&cfg.bins)
        || cfg
            .max_lag_km
            .is_some_and(|x| !x.is_finite() || x <= 0. || x > 20038.)
    {
        return Err("SDMFLOW_RANGE_LIMIT: 样本上限为 1024，距离分箱须为 6 至 32，最大滞后距离在 0 至 20038 km 之间".into());
    }
    if !matches!(cfg.source.as_str(), "environment" | "response" | "residual")
        || (cfg.source == "environment" && cfg.column.is_some())
        || (cfg.source != "environment" && !cfg.variables.is_empty())
    {
        return Err("SDMFLOW_RANGE_SOURCE: 环境使用 variables，响应或残差使用 column".into());
    }
    let mut pool = Reservoir {
        limit: cfg.sample_size,
        seed: p.seed.max(1),
        eligible: 0,
        coords: vec![],
        data: vec![],
    };
    let use_grid = cfg.source == "environment" && !p.layers.is_empty();
    let names = if use_grid {
        raster(p, &cfg, &mut pool, progress)?
    } else {
        table(p, &cfg, &mut pool, progress)?
    };
    if pool.eligible == 0 {
        return Err("SDMFLOW_RANGE_EMPTY: 无有效空间样本".into());
    }
    let mut report = variogram::estimate(
        &names,
        &pool.coords,
        &pool.data,
        cfg.bins,
        cfg.max_lag_km,
        || progress.cancelled(),
    )?;
    report["source"] = json!(cfg.source);
    report["seed"] = json!(p.seed.max(1));
    report["eligible_samples"] = json!(pool.eligible);
    report["sampling"] = json!(if use_grid {
        "uniform_valid_cells"
    } else {
        "uniform_complete_sites"
    });
    report["note"]=json!("基于球面大圆距离、经验半变异和按点对数加权拟合的球状模型。以有效变程中位数作候选边长，仅供探索。原始响应或环境变量不能代替模型残差。需检查每折样本数量和地理隔离；距离分箱宽度限制解释精度。");
    Ok(report)
}
