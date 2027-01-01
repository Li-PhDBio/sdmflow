//! Additive, named companion products for table predictions and requested
//! reference ensembles. Existing table columns and registered layers stay intact.
use super::*;

const MAX_GRID_BYTES: u64 = 128 * 1024 * 1024 * 1024;
const MAX_TABLE_ROWS: usize = 1_000_000;

pub(in crate::project) fn add(
    folder: &Path,
    p: &Project,
    b: &Bundle,
    raster: bool,
    progress: &Progress,
) -> Result<Option<Value>> {
    // Archived group member identifiers start with PA, unlike base algorithm
    // names. Individual projections are reduced to a single algorithm name.
    if b.names.is_empty()
        || !b
            .names
            .iter()
            .all(|id| id.starts_with("PA") && id.contains('_'))
    {
        return Ok(None);
    }
    if !raster {
        return table(folder, p, b, progress).map(Some);
    }
    if p.factor()
        || !p
            .ensemble_rules
            .iter()
            .any(|r| r.mode == "reference" && r.method == p.ensemble)
    {
        return Ok(None);
    }
    intervals(folder, p, b, progress).map(Some)
}

fn table(folder: &Path, p: &Project, b: &Bundle, progress: &Progress) -> Result<Value> {
    let mut input = csv::Reader::from_path(folder.join("predictions.csv"))?;
    let hdr = input.headers()?;
    let indices = table::columns(&b.names, hdr)?;
    let primary = hdr
        .iter()
        .position(|name| name == "ensemble")
        .ok_or("SDMFLOW_ENSEMBLE_PREDICTION")?;
    let members = Members::projected(p, b)?;
    let mut available = if p.ensemble_na_rm && hdr.iter().any(|s| s == "available_members") {
        Some(projection::available::Plan::new(p, b)?)
    } else {
        None
    };
    let temporary = tempfile::tempdir_in(folder)?;
    let mut outputs = Outputs::open(temporary.path())?;
    let mut values = Vec::with_capacity(b.selected.len());
    for (line, record) in input.records().enumerate() {
        if line >= MAX_TABLE_ROWS {
            return Ok(
                json!({"status":"skipped","reason":"table_limit","max_rows":MAX_TABLE_ROWS}),
            );
        }
        if line % 512 == 0 {
            progress.check()?;
        }
        let row = record?;
        if let Some(plan) = &mut available {
            let x = projection::available::read_scores(&row, &indices)?;
            let sums = plan.evaluate(&x, false)?;
            outputs.add_stack(&row[0], &sums)?;
            continue;
        }
        if p.na_rm
            && row.get(primary) == Some("")
            && indices.iter().all(|&i| row.get(i) == Some(""))
        {
            outputs.missing(&row[0])?;
            continue;
        }
        let predicted = number(&row, primary)?;
        values.clear();
        for &i in &b.selected {
            values.push(number(&row, indices[i])?);
        }
        archive::verify_values(p, &values)?;
        outputs.write(
            p,
            &members,
            &values,
            ("projection", &row[0], ""),
            (None, predicted),
            None,
        )?;
    }
    let mut info = outputs.finish(p)?;
    fs::rename(
        temporary.path().join("ensemble_outputs.csv"),
        folder.join("ensemble_outputs.csv"),
    )?;
    info["scope"] = json!(if available.is_some() {
        "available_projection_members"
    } else {
        "all_selected_projection_members"
    });
    if available.is_some() {
        info["missing_members"] = projection::available::policy(p, b, false);
    }
    info["status"] = json!("complete");
    Ok(info)
}

fn intervals(folder: &Path, p: &Project, b: &Bundle, progress: &Progress) -> Result<Value> {
    let count = b.selected.len();
    if count < 2 {
        return Ok(json!({"status":"unavailable","reason":"single_member","n_members":count}));
    }
    let file = folder.join("layers.json");
    let mut meta = archive::json_file(&file)?;
    let layers = meta["outputs"]
        .as_array_mut()
        .ok_or("SDMFLOW_LAYER_INDEX")?;
    let mut means = Layer::open(&folder.join("mean.tif"))?;
    let g = means.grid.clone();
    let mut products = if p.binary() {
        vec![
            ("lower", "EMciInf_probability"),
            ("upper", "EMciSup_probability"),
        ]
    } else {
        vec![
            ("lower", "EMciInf_response"),
            ("upper", "EMciSup_response"),
            ("cv", "EMcv"),
        ]
    };
    let bytes = (u64::from(g.height) * u64::from(g.width)).saturating_mul(4);
    let total = bytes.saturating_mul((layers.len() + products.len()) as u64);
    if total > MAX_GRID_BYTES {
        return Ok(
            json!({"status":"skipped","reason":"grid_limit","projected_bytes":total,"limit":MAX_GRID_BYTES}),
        );
    }
    let reference =
        ensemble::biomod_critical(count, p.alpha)?.ok_or("SDMFLOW_INVALID_CRITICAL_VALUE")?;
    let mut availability = if p.ensemble_na_rm && folder.join("available_members.tif").is_file() {
        Some(Layer::open(&folder.join("available_members.tif"))?)
    } else {
        None
    };
    let mut ratios = vec![0.; count + 1];
    for (n, ratio) in ratios.iter_mut().enumerate().skip(2) {
        let native = ensemble::critical(n, p.alpha)?.ok_or("SDMFLOW_INVALID_CRITICAL_VALUE")?;
        *ratio = reference / native;
    }
    let mut added = Vec::new();
    for (source, name) in products.drain(..) {
        let mut input = Layer::open(&folder.join(format!("{source}.tif")))?;
        if input.grid != g || folder.join(format!("{name}.tif")).exists() {
            return Err("SDMFLOW_ENSEMBLE_LAYER_MISMATCH".into());
        }
        // Native lower and upper already contain the mean and the same sample
        // SD. Native widths use available n; the package uses the original n.
        projection::grid(
            &folder.join(format!("{name}.tif")),
            &g,
            progress,
            |y, out| {
                let counts = availability.as_mut().map(|r| r.row(y)).transpose()?;
                for (column, ((v, &mean), &value)) in out
                    .iter_mut()
                    .zip(means.row(y)?)
                    .zip(input.row(y)?)
                    .enumerate()
                {
                    if !mean.is_finite() || !value.is_finite() {
                        continue;
                    }
                    let score = if source == "cv" {
                        value * 100.
                    } else {
                        let n = counts.map_or(count, |values| values[column] as usize);
                        if n < 2 || n > count {
                            continue;
                        }
                        mean + (value - mean) * ratios[n]
                    };
                    let stored = if p.binary() {
                        score.clamp(0., 1.)
                    } else {
                        score
                    } as f32;
                    if !stored.is_finite() {
                        return Err("SDMFLOW_NONFINITE_PROJECTION".into());
                    }
                    *v = stored;
                }
                Ok(())
            },
        )?;
        layers.push(json!(name));
        added.push(name);
    }
    let info = json!({"status":"complete","outputs":added,"n_members":count,"df":count+1,
         "alpha":p.alpha,"binary_clipped":p.binary(),"estimated_bytes":bytes*added.len() as u64,
         "source":"published_float32_mean_and_native_limits","scope":"all_selected_projection_members"});
    meta["reference_interval"] = info.clone();
    fs::write(file, serde_json::to_vec_pretty(&meta)?)?;
    Ok(info)
}
