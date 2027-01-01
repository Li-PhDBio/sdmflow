use super::*;
type Optima = BTreeMap<String, evaluation::Optimum>;
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Calibration {
    source: String,
    n: usize,
    metrics: Optima,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Thresholds {
    pub(super) ensemble: Calibration,
    pub(super) members: BTreeMap<String, Calibration>,
}
#[derive(Serialize)]
pub(super) struct Product {
    pub(super) target: String,
    pub(super) metric: String,
    pub(super) cutoff: f64,
    pub(super) output: String,
    pub(super) filtered: bool,
}
fn fit(y: &[f64], v: &[f64], source: &str) -> Result<Calibration> {
    let both = y.contains(&0.) && y.contains(&1.);
    Ok(Calibration {
        source: if both {
            source
        } else if y.is_empty() {
            "no_common_training_rows"
        } else {
            "single_class"
        }
        .into(),
        n: y.len(),
        metrics: if both {
            evaluation::projection_optima(y, v, 100)?
        } else {
            Optima::new()
        },
    })
}
fn partition(path: &Path, progress: &Progress) -> Result<Calibration> {
    let mut y = vec![];
    let mut pred = vec![];
    let mut rows = csv::Reader::from_path(path)?;
    for (i, r) in rows.records().enumerate() {
        if i % 2048 == 0 {
            progress.check()?
        }
        let r = r?;
        if r.get(0) == Some("calibration") {
            y.push(r.get(3).ok_or("SDMFLOW_SAMPLE_ROW")?.parse()?);
            pred.push(r.get(4).ok_or("SDMFLOW_SAMPLE_ROW")?.parse()?);
        }
    }
    fit(
        &y,
        &pred,
        if path.ends_with("group_predictions.csv") {
            "common_calibration"
        } else {
            "fold_calibration"
        },
    )
}
fn individual(dir: &Path, name: &str, progress: &Progress) -> Result<Calibration> {
    let mut rows = csv::Reader::from_path(dir.join("samples.csv"))?;
    let col = table::columns(&[format!("full_{name}")], rows.headers()?)?[0];
    let mut y = vec![];
    let mut pred = vec![];
    for (i, r) in rows.records().enumerate() {
        if i % 2048 == 0 {
            progress.check()?
        }
        let r = r?;
        y.push(r.get(4).ok_or("SDMFLOW_SAMPLE_ROW")?.parse()?);
        pred.push(r[col].parse()?);
    }
    fit(&y, &pred, "full_calibration")
}
// Reuse the exact cutoffs selected for this group. A missing member
// cutoff must remain missing even when the catalog has a finite default.
fn reference_roc(dir: &Path, result: &mut Thresholds) -> Result<()> {
    let meta = archive::json_file(&dir.join("members.json"))?;
    let selection = meta["selection"]
        .as_array()
        .ok_or("SDMFLOW_ENSEMBLE_SELECTION")?;
    for row in selection.iter().filter(|m| m["included"] == true) {
        let name = row["name"].as_str().ok_or("SDMFLOW_BAD_MEMBER")?;
        if let Some(m) = result
            .members
            .get_mut(name)
            .and_then(|c| c.metrics.get_mut("AUCroc"))
        {
            m.cutoff = row["training_cutoff"].as_f64();
        }
    }
    if let Some(ens) = result.ensemble.metrics.get_mut("AUCroc") {
        let mut rows = csv::Reader::from_path(dir.join("reference_scores.csv"))?;
        ens.cutoff = None;
        for record in rows.records() {
            let row = record?;
            if row.get(0) == Some("calibration") && row.get(2) == Some("AUCroc") {
                ens.cutoff = row
                    .get(3)
                    .filter(|s| !s.is_empty())
                    .map(str::parse)
                    .transpose()?;
                break;
            }
        }
    }
    Ok(())
}

pub(super) fn calibrate(
    dir: &Path,
    p: &Project,
    b: &Bundle,
    sources: Option<&[ensemble_review::Source]>,
    progress: &Progress,
) -> Result<Thresholds> {
    let mut result = Thresholds::default();
    if !p.binary() {
        return Ok(result);
    }
    if let Some(src) = sources {
        result.ensemble = partition(&dir.join("group_predictions.csv"), progress)?;
        for (name, s) in b.names.iter().zip(src) {
            let c = if s.fold > 0 {
                partition(
                    &s.dir
                        .join(format!("folds/RUN{}/{}/predictions.csv", s.fold, s.algo)),
                    progress,
                )?
            } else {
                individual(&s.dir, &s.algo, progress)?
            };
            result.members.insert(name.clone(), c);
        }
        if matches!(p.ensemble_rules.as_slice(),[rule] if rule.mode=="reference" && rule.metric=="AUCroc")
        {
            reference_roc(dir, &mut result)?;
        }
    } else if dir.join("group_predictions.csv").is_file() {
        result.ensemble = partition(&dir.join("group_predictions.csv"), progress)?;
    } else if dir.join("predictions.csv").is_file() {
        let c = partition(&dir.join("predictions.csv"), progress)?;
        result.members.insert(b.names[0].clone(), c.clone());
        result.ensemble = c;
    } else {
        let mut rows = csv::Reader::from_path(dir.join("samples.csv"))?;
        let cols = table::columns(
            &b.names
                .iter()
                .map(|s| format!("full_{s}"))
                .collect::<Vec<_>>(),
            rows.headers()?,
        )?;
        let mut pred = vec![Vec::new(); cols.len()];
        let mut y = vec![];
        let mut ens = vec![];
        let cuts = b.cuts(p.cutoff);
        for (i, r) in rows.records().enumerate() {
            if i % 1024 == 0 {
                progress.check()?
            }
            let r = r?;
            let v = table::read(&r, &cols)?;
            y.push(r.get(4).ok_or("SDMFLOW_SAMPLE_ROW")?.parse()?);
            for (dest, x) in pred.iter_mut().zip(&v) {
                dest.push(*x)
            }
            let kept = b.selected.iter().map(|&j| v[j]).collect::<Vec<_>>();
            ens.push(if p.ensemble == "EMwmean" {
                ensemble::weighted_prediction(&kept, &b.weights, true)?
            } else {
                p.aggregate(&kept, &b.weights, &cuts)?
            });
        }
        result.ensemble = fit(&y, &ens, "full_calibration")?;
        for (name, v) in b.names.iter().zip(pred) {
            progress.check()?;
            result
                .members
                .insert(name.clone(), fit(&y, &v, "full_calibration")?);
        }
    }
    Ok(result)
}
pub(super) fn products(p: &Project, b: &Bundle, t: &Thresholds) -> (Vec<Product>, Vec<Value>) {
    let mut products = vec![];
    let mut missing = vec![];
    for target in std::iter::once("ensemble").chain(b.names.iter().map(String::as_str)) {
        let c = if target == "ensemble" {
            Some(&t.ensemble)
        } else {
            t.members.get(target)
        };
        for (list, filtered) in [(&p.binary_metrics, false), (&p.filter_metrics, true)] {
            for metric in list {
                let opt = c.and_then(|cut| cut.metrics.get(metric));
                let cutoff = opt
                    .filter(|o| metric == "MPA" || o.score.is_some())
                    .and_then(|o| o.cutoff)
                    .filter(|v| (0.0..=1.).contains(v));
                let kind = if filtered { "filtered" } else { "binary" };
                if let Some(cutoff) = cutoff {
                    let prefix = if target == "ensemble" {
                        String::new()
                    } else {
                        format!("{target}_")
                    };
                    products.push(Product {
                        target: target.into(),
                        metric: metric.clone(),
                        cutoff,
                        output: format!("{prefix}{kind}_{metric}"),
                        filtered,
                    });
                } else {
                    missing.push(json!({"target":target,"metric":metric,"kind":kind,"reason":match c{None=>"missing_member_calibration",Some(v) if v.metrics.is_empty()=>v.source.as_str(),_=>"undefined_optimum"}}));
                }
            }
        }
    }
    (products, missing)
}
pub(super) fn apply_csv(folder: &Path, cols: &[Product], progress: &Progress) -> Result<()> {
    let path = folder.join("predictions.csv");
    let tmp = folder.join("projected.tmp");
    let mut rdr = csv::Reader::from_path(&path)?;
    let mut hdr = rdr.headers()?.clone();
    let mut idx = vec![];
    for c in cols {
        idx.push(
            hdr.iter()
                .position(|s| s == c.target)
                .ok_or("SDMFLOW_STACK_COLUMN")?,
        );
        hdr.push_field(&c.output);
    }
    let mut out = csv::Writer::from_path(&tmp)?;
    out.write_record(&hdr)?;
    for (i, r) in rdr.records().enumerate() {
        if i % 256 == 0 {
            progress.check()?
        }
        let mut row = r?;
        for (c, &k) in cols.iter().zip(&idx) {
            if row[k].is_empty() {
                row.push_field("");
                continue;
            }
            row.push_field(
                &evaluation::threshold(row[k].parse()?, c.cutoff, c.filtered).to_string(),
            )
        }
        out.write_record(&row)?;
    }
    out.flush()?;
    drop(out);
    drop(rdr);
    fs::rename(tmp, path)?;
    Ok(())
}
pub(super) fn apply_grid(folder: &Path, cols: &[Product], progress: &Progress) -> Result<()> {
    if cols.is_empty() {
        return Ok(());
    }
    let path = folder.join("layers.json");
    let mut layers = archive::json_file(&path)?;
    let outputs = layers["outputs"]
        .as_array_mut()
        .ok_or("SDMFLOW_LAYER_INDEX")?;
    for c in cols {
        progress.check()?;
        let name = if c.target == "ensemble" {
            "probability"
        } else {
            &c.target
        };
        let mut layer = Layer::open(&folder.join(format!("{name}.tif")))?;
        if u64::from(layer.grid.width) * u64::from(layer.grid.height) * cols.len() as u64 * 4
            > 128 * 1024u64.pow(3)
        {
            return Err("SDMFLOW_PROJECTION_SIZE".into());
        }
        ranges::grid(
            &folder.join(format!("{}.tif", c.output)),
            &layer.grid.clone(),
            progress,
            |y, row| {
                for (v, &x) in row.iter_mut().zip(layer.row(y)?) {
                    if x.is_finite() {
                        *v = evaluation::threshold(x, c.cutoff, c.filtered) as f32;
                    }
                }
                Ok(())
            },
        )?;
        outputs.push(json!(c.output));
    }
    layers["threshold_source"] = json!("../projection/thresholds.json");
    save(&path, &layers)
}
