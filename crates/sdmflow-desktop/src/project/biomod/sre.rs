//! The diagnostic exposes both the quantile envelope and its projections.
use super::*;

fn predictors(path: &Path, names: &[String]) -> Result<(csv::Reader<File>, Vec<usize>)> {
    if !(1..=24).contains(&names.len()) {
        return Err("SDMFLOW_BM_SRE_COLUMNS: 请选择 1 至 24 个环境变量".into());
    }
    let mut data = input(path)?;
    let header = data.headers()?;
    for name in names {
        index(header, name)?;
    }
    let columns = table::columns(names, header)?;
    Ok((data, columns))
}
fn limits(
    p: &Project,
    observed: &str,
    progress: &Progress,
) -> Result<(Envelope, usize, usize, Vec<usize>)> {
    if !(0. ..0.5).contains(&p.sre_quantile) || !p.categorical.is_empty() {
        return Err("SDMFLOW_BM_SRE: 需要连续变量，分位数为 0 到 0.5 之间且不含 0.5".into());
    }
    let (mut data, cols) = predictors(&p.observations, &p.table_columns)?;
    let response = if observed.is_empty() {
        None
    } else {
        Some(index(data.headers()?, observed)?)
    };
    if response.is_some_and(|j| cols.contains(&j)) {
        return Err("SDMFLOW_PREDICTOR_LEAK".into());
    }
    let mut samples = vec![Vec::new(); cols.len()];
    let (mut n, mut occ) = (0, 0);
    for (i, record) in data.records().enumerate() {
        check_row(i, progress)?;
        let row = record?;
        n += 1;
        if let Some(col) = response {
            match number(&row[col])? {
                Some(1.) => (),
                Some(0.) | None => continue,
                _ => return Err("SDMFLOW_BM_SRE_RESPONSE: 标签须为 1、0 或 NA".into()),
            }
        }
        occ += 1;
        for (&col, values) in cols.iter().zip(&mut samples) {
            if let Some(v) = number(&row[col])? {
                values.push(v)
            }
        }
    }
    let sizes = samples.iter().map(Vec::len).collect::<Vec<_>>();
    if sizes.contains(&0) {
        return Err("SDMFLOW_BM_SRE_EMPTY: 至少一个变量没有有效发生记录".into());
    }
    let mut limits = Vec::new();
    for x in &mut samples {
        x.sort_unstable_by(f64::total_cmp);
        limits.push((
            evaluation::quantile(x, p.sre_quantile),
            evaluation::quantile(x, 1. - p.sre_quantile),
        ));
    }
    Ok((Envelope { limits }, n, occ, sizes))
}
fn csv_predictions(
    env: &Envelope,
    path: &Path,
    names: &[String],
    folder: &Path,
    progress: &Progress,
) -> Result<Value> {
    let (mut rows, cols) = predictors(path, names)?;
    let mut w = csv::Writer::from_path(folder.join("predictions.csv"))?;
    w.write_record(["source_row", "SRE"])?;
    let mut valid = 0;
    let mut n = 0;
    for (i, row) in rows.records().enumerate() {
        check_row(i, progress)?;
        let row = row?;
        let x = table::complete(&row, &cols, true)?;
        valid += usize::from(x.is_some());
        w.serialize((i + 2, x.map(|data| env.predict(&data) as u8)))?;
        n += 1;
    }
    w.flush()?;
    Ok(json!({"n_input":n,"n_used":valid,"kind":"table"}))
}
fn raster(
    env: &Envelope,
    p: &Project,
    paths: &[PathBuf],
    folder: &Path,
    progress: &Progress,
) -> Result<Value> {
    let ordered = projection::sorted(paths, &p.table_columns, false)?;
    let mut data = Data::open(&ordered, p)?;
    let g = &data.grid;
    let mut valid = 0;
    let mut x = vec![0.; ordered.len()];
    if u64::from(g.width) * u64::from(g.height) > 400_000_000 {
        return Err("SDMFLOW_BM_RASTER_LIMIT".into());
    }
    projection::grid(&folder.join("SRE_binary.tif"), g, progress, |y, dst| {
        let lines = data
            .layers
            .iter_mut()
            .map(|layer| layer.row(y))
            .collect::<Result<Vec<_>>>()?;
        for (i, v) in dst.iter_mut().enumerate() {
            for (row, value) in lines.iter().zip(&mut x) {
                *value = row[i]
            }
            if x.iter().all(|v| v.is_finite()) {
                *v = env.predict(&x) as f32;
                valid += 1
            }
        }
        Ok(())
    })?;
    let info =
        json!({"outputs":["SRE_binary"],"valid_pixels":valid,"output_epsg":4326,"kind":"raster"});
    save(folder, "layers.json", &info)?;
    Ok(info)
}
pub(super) fn run(p: &Project, dir: &Path, progress: &Progress, observed: &str) -> Result<Value> {
    if !p.layers.is_empty() || p.mask.is_some() {
        return Err("SDMFLOW_BM_SRE_DATA: 训练使用变量表，待预测环境请放入情景列表".into());
    }
    let (env, n, occ, sizes) = limits(p, observed, progress)?;
    let mut items = Vec::new();
    let mut output = csv::Writer::from_path(dir.join("sre_limits.csv"))?;
    output.write_record(["variable", "lower", "upper", "n"])?;
    for ((name, &(lo, hi)), size) in p.table_columns.iter().zip(&env.limits).zip(sizes) {
        output.serialize((name, lo, hi, size))?;
        items.push(json!({"variable":name,"lower":lo,"upper":hi,"n":size}));
    }
    output.flush()?;
    let mut scenes = BTreeMap::new();
    let folder = dir.join("current");
    fs::create_dir(&folder)?;
    scenes.insert(
        "current".to_owned(),
        csv_predictions(&env, &p.observations, &p.table_columns, &folder, progress)?,
    );
    for (name, paths) in &p.scenarios {
        progress.step(format!("SRE · {name}"))?;
        let target = dir.join(name);
        fs::create_dir(&target)?;
        let info = if table::csv(paths) {
            csv_predictions(&env, &paths[0], &p.table_columns, &target, progress)?
        } else {
            raster(&env, p, paths, &target, progress)?
        };
        scenes.insert(name.clone(), info);
    }
    Ok(
        json!({"operation":"bm_SRE","n_input":n,"occurrences":occ,"quant":p.sre_quantile,
        "limits":items,"scenes":scenes,"file":"sre_limits.csv"}),
    )
}
