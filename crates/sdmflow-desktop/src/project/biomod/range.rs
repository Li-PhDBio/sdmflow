use super::*;
use projection::ranges::{self, Change};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Binary,
    Ordinal,
    Numeric,
}

fn value(kind: Basis, threshold: Option<f64>, v: f64) -> Result<f64> {
    if !v.is_finite() {
        return Ok(v);
    }
    match kind {
        Basis::Binary if threshold.is_some() => Ok(f64::from(v >= threshold.unwrap_or(0.5))),
        Basis::Binary if v != 0. && v != 1. => {
            Err("SDMFLOW_BM_RANGE_BINARY: 非二元数据需要指定截断值".into())
        }
        Basis::Ordinal if v.fract() != 0. || v < 0. || v > 9_007_199_254_740_991. => {
            Err("SDMFLOW_BM_RANGE_ORDINAL: 等级须从 0 起并使用非负整数".into())
        }
        Basis::Numeric if v < 0. => Err("SDMFLOW_BM_RANGE_NUMERIC: 丰度或适生度不能为负".into()),
        _ => Ok(v),
    }
}
fn change(kind: Basis) -> Change {
    match kind {
        Basis::Binary => Change::Binary,
        Basis::Ordinal => Change::Ordinal,
        Basis::Numeric => Change::Numeric,
    }
}

pub(super) fn run(
    p: &Project,
    stage: &Path,
    progress: &Progress,
    basis: Basis,
    current: &[String],
    future: &[String],
    threshold: Option<f64>,
) -> Result<Value> {
    if threshold.is_some_and(|v| !v.is_finite() || !matches!(basis, Basis::Binary))
        || !p.scenarios.is_empty()
    {
        return Err(
            "SDMFLOW_BM_RANGE_OPTIONS: 仅二元转换使用阈值，请直接指定当前和未来列或两期栅格".into(),
        );
    }
    let rows = if p.layers.is_empty() {
        compare_table(
            &p.observations,
            stage,
            progress,
            basis,
            current,
            future,
            threshold,
        )?
    } else {
        if !(2..=65).contains(&p.layers.len())
            || !p.observations.as_os_str().is_empty()
            || !current.is_empty()
            || !future.is_empty()
        {
            return Err(
                "SDMFLOW_BM_RANGE_LAYERS: 栅格第一层为基期，其余为对照期，不要同时指定记录表"
                    .into(),
            );
        }
        let mut rows = Vec::new();
        let mut seen = 0_u64;
        for (i, file) in p.layers.iter().skip(1).enumerate() {
            progress.step(format!("biomod2 · 范围比较 {}", i + 1))?;
            let mut first = Layer::open(&p.layers[0])?;
            let mut last = Layer::open(file)?;
            if first.projection.is_some() || last.projection.is_some() || first.grid != last.grid {
                return Err("SDMFLOW_BM_RANGE_GRID: 两期栅格须为相同网格的 EPSG:4326".into());
            }
            seen += u64::from(first.grid.width) * u64::from(first.grid.height);
            if seen > 400_000_000 {
                return Err("SDMFLOW_BM_RASTER_LIMIT".into());
            }
            let tag = format!("R{:03}", i + 1);
            let target = stage.join(&tag);
            let mut stats = ranges::compare_layers(
                &mut first,
                &mut last,
                change(basis),
                &target,
                progress,
                |v| value(basis, threshold, v),
            )?;
            stats["folder"] = json!(tag);
            stats["from"] = json!(p.layers[0].file_name().and_then(|s| s.to_str()));
            stats["to"] = json!(file.file_name().and_then(|s| s.to_str()));
            save(&target, "range.json", &stats)?;
            save(
                &target,
                "layers.json",
                &json!({"outputs":if matches!(basis,Basis::Binary){vec!["change"]}else{vec!["change","difference"]},
                "output_epsg":4326,"valid_pixels":stats["common_cells"]}),
            )?;
            rows.push(stats);
        }
        rows
    };
    let mut table = csv::Writer::from_path(stage.join("range_summary.csv"))?;
    let keys = [
        "Loss",
        "Stable_Pres",
        "Stable_Abs",
        "Gain",
        "PercLoss",
        "PercGain",
        "SpeciesRangeChange",
        "CurrentRangeSize",
        "FutureRangeSize.NoDisp",
        "FutureRangeSize.FullDisp",
    ];
    table.write_record(
        ["pair", "current", "future", "common_cells", "status"]
            .into_iter()
            .chain(keys),
    )?;
    for (i, row) in rows.iter().enumerate() {
        let mut values = vec![
            (i + 1).to_string(),
            row["from"].as_str().unwrap_or("").into(),
            row["to"].as_str().unwrap_or("").into(),
            row["common_cells"].to_string(),
            row["percentage_status"].as_str().unwrap_or("").into(),
        ];
        values.extend(keys.iter().map(|k| {
            row["biomod2"][k]
                .as_f64()
                .map(|v| v.to_string())
                .unwrap_or_default()
        }));
        table.write_record(values)?;
    }
    table.flush()?;
    Ok(
        json!({"operation":"bm_RangeSize","basis":basis,"threshold":threshold,"comparisons":rows,"file":"range_summary.csv"}),
    )
}

fn compare_table(
    path: &Path,
    dir: &Path,
    progress: &Progress,
    basis: Basis,
    current: &[String],
    future: &[String],
    threshold: Option<f64>,
) -> Result<Vec<Value>> {
    if current.is_empty()
        || future.is_empty()
        || future.len() > 64
        || current.len() != 1 && current.len() != future.len()
    {
        return Err("SDMFLOW_BM_RANGE_COLUMNS: 需要一列基期或每个未来列对应一列基期".into());
    }
    let mut reader = input(path)?;
    let h = reader.headers()?;
    let mut pairs = Vec::new();
    let mut indices = HashSet::new();
    for (i, name) in future.iter().enumerate() {
        let first = &current[i % current.len()];
        let cols = (index(h, first)?, index(h, name)?);
        if !indices.insert(cols) {
            return Err("SDMFLOW_BM_RANGE_PAIRS: 变化配对重复".into());
        }
        pairs.push(cols);
    }
    let mut values = vec![Vec::new(); pairs.len()];
    for (i, row) in reader.records().enumerate() {
        check_row(i, progress)?;
        if (i + 1) * pairs.len() > 5_000_000 {
            return Err("SDMFLOW_BM_RANGE_LIMIT: 比较最多 500 万个位置".into());
        }
        let row = row?;
        let parse = |col: usize| value(basis, threshold, number(&row[col])?.unwrap_or(f64::NAN));
        for (slot, &(a, b)) in values.iter_mut().zip(&pairs) {
            slot.push((parse(a)?, parse(b)?))
        }
    }
    let mut file = csv::Writer::from_path(dir.join("range_values.csv"))?;
    file.write_record(["pair", "source_row", "change", "difference"])?;
    let mut rows = Vec::new();
    let kind = change(basis);
    for (j, column) in values.into_iter().enumerate() {
        if column.is_empty() {
            return Err("SDMFLOW_BM_EMPTY".into());
        }
        let (lo, hi) = column
            .iter()
            .flat_map(|&(x, y)| [x, y])
            .filter(|x| x.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                (a.min(x), b.max(x))
            });
        let mut range = Range::default();
        for (i, (x, y)) in column.iter().copied().enumerate() {
            check_row(i, progress)?;
            let mut code = None;
            let mut diff = None;
            if x.is_finite() && y.is_finite() {
                let v = kind.observe(&mut range, x, y);
                code = Some(v);
                diff = Some(match basis {
                    Basis::Binary => f64::from(v),
                    Basis::Ordinal => y - x,
                    Basis::Numeric if hi > lo => (y - x) / (hi - lo),
                    Basis::Numeric => 0.,
                });
            }
            file.serialize((j + 1, i + 2, code, diff))?;
        }
        let common = range.loss + range.stable_pres + range.stable_abs + range.gain;
        rows.push(json!({"from":current[j%current.len()],"to":future[j],"basis":kind.basis(),
            "n_input":column.len(),"common_cells":common,"biomod2":ranges::package_report(&range),
            "unrounded":range.report(),"percentage_status":if common==0{"no_common_cells"}else if range.loss+range.stable_pres==0{"zero_baseline"}else{"ok"}}));
    }
    file.flush()?;
    Ok(rows)
}
