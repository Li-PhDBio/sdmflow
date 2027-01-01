use super::*;

pub(super) fn run(
    p: &Project,
    dir: &Path,
    progress: &Progress,
    settings: &Request,
    obs: &str,
    pred: &str,
) -> Result<Value> {
    if !p.scenarios.is_empty()
        || !settings.obs.is_empty()
        || !settings.fit.is_empty()
        || settings.contingency.is_some()
    {
        return Err("SDMFLOW_BM_INPUT: 文件任务只接收所选输入文件，不能混入内联数据".into());
    }
    if !p.layers.is_empty() {
        return raster(p, dir, progress, settings);
    }
    let mut reader = input(&p.observations)?;
    let header = reader.headers()?;
    let transform = settings.operation == Operation::BinaryTransformation;
    let y = if transform {
        None
    } else {
        Some(index(header, obs)?)
    };
    let x = index(header, pred)?;
    if Some(x) == y {
        return Err("SDMFLOW_BM_COLUMNS: 观测列与预测列必须不同".into());
    }
    let mut request = settings.clone();
    for (i, record) in reader.records().enumerate() {
        check_row(i, progress)?;
        let row = record?;
        let actual = y.map(|j| number(&row[j])).transpose()?.flatten();
        request.push_row(actual, number(&row[x])?)?;
    }
    if request.fit.is_empty() {
        return Err("SDMFLOW_BM_EMPTY".into());
    }
    progress.step("biomod2 · 计算指标和阈值")?;
    let mut report = stats::evaluate(&request)?;
    if transform {
        let mut table = csv::Writer::from_path(dir.join("transformed.csv"))?;
        table.write_record(["source_row", "prediction", "transformed"])?;
        for (i, (src, out)) in request
            .fit
            .iter()
            .zip(report.transformed.drain(..))
            .enumerate()
        {
            check_row(i, progress)?;
            table.serialize((i + 2, src, out.map(|v| v.to_string())))?
        }
        table.flush()?;
    } else {
        let mut table = csv::Writer::from_path(dir.join("statistics.csv"))?;
        for item in &report.results {
            table.serialize(item)?
        }
        table.flush()?;
    }
    let mut body = json!(report);
    body["file"] = json!(if transform {
        "transformed.csv"
    } else {
        "statistics.csv"
    });
    Ok(body)
}

fn raster(p: &Project, dir: &Path, progress: &Progress, settings: &Request) -> Result<Value> {
    if settings.operation != Operation::BinaryTransformation
        || !p.observations.as_os_str().is_empty()
    {
        return Err("SDMFLOW_BM_RASTER: 栅格仅用于独立二值或过滤转换".into());
    }
    let cuts = match &settings.threshold {
        Some(Threshold::One(t)) => vec![*t; p.layers.len()],
        Some(Threshold::Many(v)) if v.len() == p.layers.len() => v.clone(),
        _ => return Err("SDMFLOW_BM_CUTOFF: 需要单个阈值，或逐层指定阈值".into()),
    };
    let mut products = Vec::new();
    let mut n = 0_u64;
    let mut seen = 0_u64;
    for (i, (file, cut)) in p.layers.iter().zip(cuts).enumerate() {
        if !cut.is_finite() {
            return Err("SDMFLOW_BM_CUTOFF".into());
        }
        let mut layer = Layer::open(file)?;
        if layer.projection.is_some() {
            return Err("SDMFLOW_BM_CRS: 独立转换需 EPSG:4326".into());
        }
        let g = layer.grid.clone();
        let label = format!("L{:03}", i + 1);
        let folder = dir.join(&label);
        fs::create_dir(&folder)?;
        let product = if settings.do_filtering {
            "filtered_score"
        } else {
            "binary"
        };
        seen += u64::from(g.width) * u64::from(g.height);
        if seen > 400_000_000 {
            return Err("SDMFLOW_BM_RASTER_LIMIT".into());
        }
        let mut valid = 0u64;
        projection::grid(
            &folder.join(format!("{product}.tif")),
            &g,
            progress,
            |y, row| {
                for (dst, &v) in row.iter_mut().zip(layer.row(y)?) {
                    if !v.is_finite() {
                        continue;
                    }
                    let val = evaluation::threshold(v, cut, settings.do_filtering) as f32;
                    if val == -9999. || !val.is_finite() {
                        return Err(
                            "SDMFLOW_BM_VALUE: 不能用 Float32 表示结果或与 NoData 冲突".into()
                        );
                    }
                    *dst = val;
                    valid += 1;
                }
                Ok(())
            },
        )?;
        let item = json!({"folder":label,"outputs":[product],"threshold":cut,"valid_pixels":valid,
            "source":file.file_name().and_then(|s|s.to_str()),"output_epsg":4326});
        save(&folder, "layers.json", &item)?;
        n += valid;
        products.push(item);
    }
    Ok(
        json!({"operation":"bm_BinaryTransformation","n_input":seen,"n_used":n,"omitted":seen-n,"layers":products}),
    )
}

pub(super) fn sample(
    p: &Project,
    dir: &Path,
    progress: &Progress,
    observed: &str,
    ratio: f64,
) -> Result<Value> {
    let mut reader = input(&p.observations)?;
    let col = index(reader.headers()?, observed)?;
    let mut labels = Vec::new();
    for (i, row) in reader.records().enumerate() {
        check_row(i, progress)?;
        labels.push(match number(&row?[col])? {
            Some(1.) => 1u8,
            Some(0.) => 0,
            _ => return Err(format!("SDMFLOW_BM_BINARY: 第 {} 行响应必须是 0 或 1", i + 2).into()),
        });
    }
    let selected = sdmflow_engine::sampling::binary_folds(&labels, "sample", 2, ratio, p.seed, 1)?;
    let mut table = csv::Writer::from_path(dir.join("calibration.csv"))?;
    table.write_record(["source_row", "response", "calibration", "validation"])?;
    let mut training = 0;
    let mut pres = 0;
    for (i, (&value, group)) in labels.iter().zip(selected).enumerate() {
        table.serialize((i + 2, value, group == 0, group == 1))?;
        training += usize::from(group == 0);
        pres += usize::from(group == 0 && value == 1);
    }
    table.flush()?;
    Ok(
        json!({"operation":"bm_SampleBinaryVector","seed":p.seed,"ratio":ratio,"n_input":labels.len(),
        "occurrences":labels.iter().filter(|&&v|v==1).count(),"calibration":training,"validation":labels.len()-training,
        "calibration_presences":pres,"file":"calibration.csv"}),
    )
}
