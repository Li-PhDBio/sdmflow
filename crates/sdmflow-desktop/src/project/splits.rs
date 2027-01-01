use super::*;

pub(super) fn check_input(p: &Project) -> Result<String> {
    fn species(file: &Path, fallback: Option<&str>) -> Result<String> {
        if file.metadata()?.len() > 64 * 1024 * 1024 {
            return Err("SDMFLOW_TABLE_SIZE".into());
        }
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_path(file)?;
        let col = reader.headers()?.iter().position(|name| {
            matches!(
                name.to_ascii_lowercase().as_str(),
                "species" | "scientificname" | "物种"
            )
        });
        let row = reader.records().next().ok_or("SDMFLOW_EMPTY_INPUT")??;
        let label = col
            .map(|j| &row[j])
            .or(fallback)
            .ok_or("SDMFLOW_SPECIES_MISSING")?;
        Ok(label.to_string())
    }
    let taxon = enmeval::input_options(p).and_then(|o| o.taxon.as_deref());
    let training = species(&p.observations, taxon)?;
    if let Some(file) = &p.evaluation {
        if species(file, taxon)? != training {
            return Err("SDMFLOW_SPECIES_MISMATCH: 训练与验证表的物种不一致".into());
        }
    }
    for name in &p.table_columns {
        let col = name.to_ascii_lowercase();
        if matches!(
            col.as_str(),
            "species"
                | "scientificname"
                | "物种"
                | "response"
                | "presence"
                | "pa"
                | "presence_absence"
                | "occurrencestatus"
                | "出现"
                | "有无"
                | "fold"
                | "折号"
                | "weight"
                | "权重"
        ) || p
            .calibration_column
            .as_ref()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
            || col.starts_with("_alldata_run")
            || col.starts_with("_pa")
            || ["pa", "fold"].iter().any(|prefix| {
                col.strip_prefix(prefix)
                    .is_some_and(|s| s.parse::<u32>().is_ok())
            })
        {
            return Err(format!(
                "SDMFLOW_PREDICTOR_LEAK: 不能将标签、权重或分组列 {name} 用作预测变量"
            )
            .into());
        }
    }
    Ok(training)
}

fn calibration_header(p: &Project, pa: usize) -> String {
    if p.pseudo_absence == "user" {
        format!("_PA{pa}_RUN")
    } else {
        "_allData_RUN".into()
    }
}
pub(super) fn count(p: &Project) -> Result<usize> {
    match p.cv.as_str() {
        "strat_both" => Ok(2),
        "env_all" => Ok(p.layers.len() + p.table_columns.len()),
        "calibration" if p.calibration_column.is_none() => {
            let mut rdr = csv::ReaderBuilder::new()
                .trim(csv::Trim::All)
                .from_path(&p.observations)?;
            let h = rdr.headers()?;
            let mut total = None;
            for pa in 1..=p.pa_repetitions {
                let prefix = calibration_header(p, pa).to_ascii_lowercase();
                let mut found = Vec::new();
                for name in h {
                    if let Some(v) = name.to_ascii_lowercase().strip_prefix(&prefix) {
                        found.push(v.parse::<usize>().map_err(|_| "SDMFLOW_BAD_RUN_COLUMN")?);
                    }
                }
                found.sort_unstable();
                if found.is_empty()
                    || found.len() > 50
                    || found.iter().enumerate().any(|(i, &n)| n != i + 1)
                    || total.is_some_and(|n| n != found.len())
                {
                    return Err(format!(
                        "SDMFLOW_BAD_RUN_COLUMN: 需要从 {}1 开始的连续训练掩码列",
                        calibration_header(p, pa)
                    )
                    .into());
                }
                total = Some(found.len());
            }
            Ok(total.unwrap_or(0))
        }
        _ => Ok(p.cv_repetitions),
    }
}
pub(super) fn resolve(p: &mut Project, run: usize) {
    match p.cv.as_str() {
        "calibration" if p.calibration_column.is_none() => {
            p.calibration_column = Some(format!("{}{run}", calibration_header(p, p.pa_column)))
        }
        "strat_both" => {
            p.cv = if run == 1 {
                "strat_x".into()
            } else {
                "strat_y".into()
            }
        }
        "env_all" => p.cv = format!("env:{run}"),
        _ => (),
    }
}
pub(super) fn check_mask(
    rows: &[Record],
    groups: usize,
    stratified: bool,
    binary: bool,
) -> Result<usize> {
    for label in 0..groups {
        let mut train = false;
        let mut test = false;
        for r in rows {
            if r.fold == 0 && (!stratified || r.y == label as f64) {
                train = true
            }
            if r.fold == 1 && (!binary || r.y == label as f64) {
                test = true
            }
        }
        if !train || !test {
            return Err("SDMFLOW_BAD_CALIBRATION: 训练掩码缺少必要的训练或验证类别".into());
        }
    }
    Ok(1)
}
