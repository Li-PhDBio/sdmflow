//! Training-time environmental support diagnostics. The prediction mask is authoritative.
//! A missing predictor or a failed transform must never become AOA=0 (unsupported).
use super::*;
use sdmflow_engine::aoa::{Aoa, DensityBoundary, Encoding, Prediction, MAX_COLUMNS};
use serde_json::Value;
use std::io::{Read, Seek, Write};

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AoaOptions {
    pub density: bool,
    pub lpd_boundary: DensityBoundary,
    pub pair_sample: usize,
    pub encode_factors: bool,
}

pub(super) fn validate(p: &Project) -> Result<()> {
    if !p.aoa {
        return Ok(());
    }
    let options = p.aoa_options.clone().unwrap_or_default();
    Aoa::row_limit(options.pair_sample)?;
    if !p.categorical.is_empty() && !options.encode_factors {
        return Err("SDMFLOW_AOA_CATEGORICAL: 分类预测变量须显式启用 AOA 全水平哑变量编码".into());
    }
    if !p.prediction_stacks.is_empty() {
        return Err("SDMFLOW_AOA_STACK: 预测栈没有用于计算相异度的环境变量".into());
    }
    Ok(())
}

pub(super) struct Support {
    model: Aoa,
    encoding: Encoding,
    options: AoaOptions,
    bounds: Vec<(f64, f64)>,
}

struct Estimate {
    value: Prediction,
    lpd: Option<usize>,
    outside_univariate: bool,
}

impl Support {
    fn predict(&self, row: &[f64]) -> Result<Estimate> {
        let mut buf = [0.; MAX_COLUMNS];
        let point = self.encoding.transform(row, &mut buf)?;
        let (value, lpd) = if self.options.density {
            let (v, n) = self
                .model
                .predict_with_boundary(point, self.options.lpd_boundary)?;
            (v, Some(n))
        } else {
            (self.model.predict(point)?, None)
        };
        let outside_univariate = point
            .iter()
            .zip(&self.bounds)
            .any(|(v, (lo, hi))| v < lo || v > hi);
        Ok(Estimate {
            value,
            lpd,
            outside_univariate,
        })
    }
}

pub(super) fn fit(
    p: &Project,
    names: &[String],
    rows: &[Record],
    progress: &Progress,
) -> Result<Option<Support>> {
    if !p.aoa {
        return Ok(None);
    }
    let options = p.aoa_options.clone().unwrap_or_default();
    let limit = Aoa::row_limit(options.pair_sample)?;
    if rows.len() > limit {
        return Err(format!(
            "SDMFLOW_AOA_SIZE: {} 条记录超过当前模式上限 {limit}，大数据请显式指定 pair_sample",
            rows.len()
        )
        .into());
    }
    progress.step("按全量拟合采用的变量及分折计算环境支持度")?;
    let keep = screening::select(p, names, rows, 0)?
        .map(|s| s.indices)
        .unwrap_or_else(|| (0..names.len()).collect());
    let encoding = Encoding::fit(
        names,
        &keep,
        &p.categorical,
        rows.iter().map(|r| r.x.as_slice()),
    )?;
    let mut features = Vec::with_capacity(rows.len());
    let mut bounds = vec![(f64::INFINITY, f64::NEG_INFINITY); encoding.encoded().len()];
    let mut buf = [0.; MAX_COLUMNS];
    for (i, row) in rows.iter().enumerate() {
        if i % 2048 == 0 {
            progress.check()?;
        }
        let point = encoding.transform(&row.x, &mut buf)?;
        for (&value, (lo, hi)) in point.iter().zip(&mut bounds) {
            *lo = lo.min(value);
            *hi = hi.max(value);
        }
        features.push(point.to_vec());
    }
    let folds: Vec<_> = rows.iter().map(|r| r.fold).collect();
    let model = Aoa::fit_large(&features, &folds, None, options.pair_sample, p.seed, || {
        progress.cancelled()
    })?;
    Ok(Some(Support {
        model,
        encoding,
        options,
        bounds,
    }))
}

pub(super) fn publish(
    p: &Project,
    names: &[String],
    root: &Path,
    support: Option<&Support>,
    progress: &Progress,
) -> Result<()> {
    let Some(support) = support else {
        return Ok(());
    };
    let mut scenes = BTreeMap::new();
    let current = std::iter::once(("current", &p.layers));
    let others = p
        .scenarios
        .iter()
        .map(|(name, paths)| (name.as_str(), paths));
    for (name, paths) in current.chain(others) {
        progress.step(format!("环境相异度及模型适用范围  {name}"))?;
        let dir = root.join(name);
        let stats = if dir.join("layers.json").is_file() {
            raster(p, &dir, support, names, progress)?
        } else {
            let source = paths.first().unwrap_or(&p.observations);
            append_table(source, &dir, support, names, progress)?
        };
        scenes.insert(name, stats);
    }
    let model = &support.model;
    let di = model.training_di();
    let metadata = json!({
        "schema": 1, "method":"L2", "scope":"base_training_and_environment_scenarios",
        "n_train":di.len(), "n_validation":di.iter().flatten().count(),
        "cv":p.cv, "cv_column":p.cv_column, "pa_column":p.pa_column,
        "fold_policy":"exclude_same_fold_and_skip_fold_zero_as_test",
        "variables":support.encoding.encoded(),"source_variables":names,
        "retained_variables":support.encoding.retained(),"encoded_columns":support.encoding.encoded(),
        "column_limit":MAX_COLUMNS,"row_limit":Aoa::row_limit(support.options.pair_sample)?,
        "options":support.options,"training_bounds":support.bounds,
        "means":model.means(),"sample_sd":model.scales(),"weights":model.weights(),
        "normalization":model.normalization(),"exact_nearest_neighbors":true,
        "lpd_radius":model.radius(),"density":support.options.density,
        "lpd_rule": match support.options.lpd_boundary {
            DensityBoundary::Inclusive=>"standardized_distance <= lpd_radius",
            DensityBoundary::Strict=>"standardized_distance / mean_distance < DI_threshold"
        },
        "lpd_boundary":support.options.lpd_boundary,"lpd_reference_boundary":"strict",
        "lpd_reference":"https://github.com/cran/CAST/blob/1.1.2/R/aoa.R#L384",
        "lpd_boundary_note":"inclusive 包含半径上的邻点，strict 采用 CAST 的严格小于规则。等距和零半径时计数可能不同。AOA 本身始终按 DI 不超过阈值判定。",
        "interpretation":"AOA 与 LPD 反映环境样本支持程度，不是独立泛化验证。抽样标准误仅描述点对均距估计。",
        "mean_pairwise_distance":model.mean_distance(), "threshold":model.threshold(),
        "threshold_rule":"min(max, Q3 + 1.5 * IQR), type 7",
        "classification":"DI <= threshold (f64 before raster quantization)",
        "training_di_in_samples_csv_order":di, "scenarios":scenes,
        "reference":"https://doi.org/10.1111/2041-210X.13650"
    });
    fs::write(root.join("aoa.json"), serde_json::to_vec_pretty(&metadata)?)?;
    Ok(())
}

#[derive(Default)]
struct Counts {
    valid: u64,
    inside: u64,
    outside_univariate: u64,
    unsupported_combination: u64,
    lpd_total: Option<u64>,
    lpd_max: Option<usize>,
}

impl Counts {
    fn observe(&mut self, estimate: &Estimate) {
        self.valid += 1;
        self.inside += u64::from(estimate.value.inside);
        self.outside_univariate += u64::from(estimate.outside_univariate);
        self.unsupported_combination +=
            u64::from(!estimate.value.inside && !estimate.outside_univariate);
        if let Some(n) = estimate.lpd {
            *self.lpd_total.get_or_insert(0) += n as u64;
            self.lpd_max = Some(self.lpd_max.unwrap_or(0).max(n));
        }
    }

    fn report(&self, format: &str, total: u64) -> Value {
        json!({
            "format":format,"total":total,"valid":self.valid,"missing":total-self.valid,
            "inside":self.inside,"outside":self.valid-self.inside,
            "fraction_inside":(self.valid>0).then(||self.inside as f64/self.valid as f64),
            "outside_univariate":self.outside_univariate,
            "outside_within_variable_ranges":self.unsupported_combination,
            "lpd_total":self.lpd_total,"lpd_max":self.lpd_max,
            "lpd_mean":self.lpd_total.map(|total|total as f64/self.valid as f64)
        })
    }
}

fn append_table(
    source: &Path,
    dir: &Path,
    model: &Support,
    names: &[String],
    progress: &Progress,
) -> Result<Value> {
    let path = dir.join("predictions.csv");
    let temp = dir.join("predictions-aoa.tmp");
    let mut input = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(source)?;
    let columns = table::columns(names, input.headers()?)?;
    let mut previous = csv::Reader::from_path(&path)?;
    let mut output = csv::Writer::from_path(&temp)?;
    let mut headers = previous.headers()?.clone();
    headers.push_field("DI");
    headers.push_field("AOA");
    if model.options.density {
        headers.push_field("LPD");
    }
    output.write_record(&headers)?;
    let mut counts = Counts::default();
    let mut saved = previous.records();
    let mut total = 0;
    for (i, row) in input.records().enumerate() {
        if i % 256 == 0 {
            progress.check()?;
        }
        total += 1;
        let in_row = row?;
        let mut record = saved.next().ok_or("SDMFLOW_AOA_ROWS")??;
        if record.get(0).and_then(|k| k.parse::<usize>().ok()) != Some(i + 2) {
            return Err("SDMFLOW_AOA_ROWS: 记录和预测顺序不同".into());
        }
        let Some(point) = table::complete(&in_row, &columns, true)? else {
            while record.len() < headers.len() {
                record.push_field("")
            }
            output.write_record(&record)?;
            continue;
        };
        let estimate = model.predict(&point)?;
        record.push_field(&estimate.value.di.to_string());
        record.push_field(if estimate.value.inside { "1" } else { "0" });
        if let Some(n) = estimate.lpd {
            record.push_field(&n.to_string());
        }
        output.write_record(&record)?;
        counts.observe(&estimate);
    }
    if saved.next().is_some() {
        return Err("SDMFLOW_AOA_ROWS".into());
    }
    output.flush()?;
    drop(output);
    drop(previous);
    fs::rename(temp, path)?;
    Ok(counts.report("csv", total))
}

fn raster(
    p: &Project,
    dir: &Path,
    model: &Support,
    names: &[String],
    progress: &Progress,
) -> Result<Value> {
    let manifest = dir.join("layers.json");
    let mut meta = archive::json_file(&manifest)?;
    let paths: Vec<PathBuf> = serde_json::from_value(meta["input_layers"].clone())?;
    let Data {
        names: ordered,
        grid,
        mut layers,
    } = Data::open(&paths, p)?;
    let mut mask = Layer::open(&dir.join("clamping.tif"))?;
    if ordered != names || grid != mask.grid {
        return Err("SDMFLOW_AOA_GRID: 输入环境与正式输出网格不一致".into());
    }
    let cells = u64::from(grid.width) * u64::from(grid.height);
    let outputs = meta["outputs"]
        .as_array_mut()
        .ok_or("SDMFLOW_LAYER_INDEX")?;
    let density = model.options.density;
    let bytes_per_cell = 4 * (outputs.len() as u64 + 2) + 1 + 8 * u64::from(density);
    if cells.saturating_mul(bytes_per_cell) > 128 * 1024u64.pow(3) {
        return Err("SDMFLOW_PROJECTION_SIZE".into());
    }
    outputs.extend([json!("DI"), json!("AOA")]);
    if density {
        outputs.push(json!("LPD"));
    }

    // One byte per cell on temporary disk preserves the classification from f64.
    let mut scratch = tempfile::tempfile_in(dir)?;
    let mut flags = vec![u8::MAX; grid.width as usize];
    let mut density_file = density.then(|| tempfile::tempfile_in(dir)).transpose()?;
    let mut lpd = vec![u8::MAX; if density { grid.width as usize * 4 } else { 0 }];
    let mut point = vec![0.; names.len()];
    let mut counts = Counts::default();
    projection::grid(&dir.join("DI.tif"), &grid, progress, |y, dest| {
        flags.fill(u8::MAX);
        lpd.fill(u8::MAX);
        let valid = mask.row(y)?;
        let columns = layers
            .iter_mut()
            .map(|l| l.row(y))
            .collect::<Result<Vec<_>>>()?;
        for (i, dst) in dest.iter_mut().enumerate() {
            if i % 2048 == 0 {
                progress.check()?;
            }
            if !valid[i].is_finite() {
                continue;
            }
            for (x, col) in point.iter_mut().zip(&columns) {
                *x = col[i];
            }
            let estimate = model.predict(&point)?;
            *dst = estimate.value.di as f32;
            if !dst.is_finite() {
                return Err("SDMFLOW_AOA_DISTANCE: DI 超出 Float32 范围".into());
            }
            flags[i] = u8::from(estimate.value.inside);
            if let Some(n) = estimate.lpd {
                lpd[i * 4..i * 4 + 4].copy_from_slice(&(n as u32).to_le_bytes());
            }
            counts.observe(&estimate);
        }
        scratch.write_all(&flags)?;
        if let Some(file) = &mut density_file {
            file.write_all(&lpd)?;
        }
        Ok(())
    })?;
    if meta["valid_pixels"].as_u64() != Some(counts.valid) {
        return Err("SDMFLOW_AOA_GRID: 有效像元数与正式结果不同".into());
    }
    scratch.rewind()?;
    projection::grid(&dir.join("AOA.tif"), &grid, progress, |_, dest| {
        scratch.read_exact(&mut flags)?;
        for (v, &flag) in dest.iter_mut().zip(&flags) {
            if flag != u8::MAX {
                *v = f32::from(flag);
            }
        }
        Ok(())
    })?;
    if let Some(mut file) = density_file {
        file.rewind()?;
        projection::grid(&dir.join("LPD.tif"), &grid, progress, |_, dest| {
            file.read_exact(&mut lpd)?;
            for (v, &bytes) in dest.iter_mut().zip(lpd.as_chunks::<4>().0) {
                let n = u32::from_le_bytes(bytes);
                if n != u32::MAX {
                    *v = n as f32;
                }
            }
            Ok(())
        })?;
    }
    meta["applicability"] = json!({"source":"../aoa.json","threshold":model.model.threshold(),
        "DI":"dissimilarity_index","AOA":"1=inside,0=outside"});
    if density {
        meta["applicability"]["LPD"] = json!("training_rows_within_DI_threshold");
        meta["applicability"]["lpd_boundary"] = json!(model.options.lpd_boundary);
    }
    fs::write(manifest, serde_json::to_vec_pretty(&meta)?)?;
    Ok(counts.report("geotiff", cells))
}
