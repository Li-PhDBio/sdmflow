//! Compare the two estimands without modifying either published prediction.
use super::*;
use serde_json::Value;

const EPSILON: f64 = 1e-6;

fn sum(weights: &Value) -> Option<f64> {
    let weights = weights.as_array().filter(|a| !a.is_empty())?;
    weights.iter().map(Value::as_f64).sum()
}

pub(in crate::project) fn policy(dir: &Path, report: &Value) -> Result<()> {
    let mut w = csv::Writer::from_path(dir.join("ensemble_policy.csv"))?;
    let header = [
        "member",
        "algorithm",
        "fold",
        "dataset",
        "metric",
        "score",
        "included",
        "excluded_reason",
        "primary_method",
        "mode",
        "training_cutoff",
        "actual_cutoff",
        "reference_cutoff",
        "weight",
        "reference_weight",
        "weight_sum",
        "reference_weight_sum",
        "weight_exclusion",
        "primary_weight",
    ];
    w.write_record(header)?;
    let aux = &report["reference_comparison"];
    let mut k = 0;
    for member in report["selection"]
        .as_array()
        .ok_or("SDMFLOW_ENSEMBLE_SELECTION")?
    {
        let included = member["included"] == true;
        let calibrated = if included {
            aux["cuts"][k].clone()
        } else {
            Value::Null
        };
        let rounded = if included {
            aux["rounded"][k].clone()
        } else {
            Value::Null
        };
        let row = [
            &member["name"],
            &member["algorithm"],
            &member["fold"],
            &member["dataset"],
            &report["metric"],
            &member["score"],
            &member["included"],
            &member["exclusion"],
            &report["method"],
            &report["mode"],
            &member["training_cutoff"],
            &member["vote_cutoff"],
            &calibrated,
            &member["weight"],
            &rounded,
            &json!(sum(&report["weights"])),
            &json!(sum(&aux["rounded"])),
            &member["weight_exclusion"],
            &member["primary_weight"],
        ]
        .map(|v| match v {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            _ => v.to_string(),
        });
        w.write_record(row)?;
        if included {
            k += 1;
        }
    }
    w.flush()?;
    Ok(())
}

#[derive(Default)]
struct Delta {
    common: usize,
    mask_difference: usize,
    higher: usize,
    lower: usize,
    flips: usize,
    max_abs: f64,
    sum_abs: f64,
}
impl Delta {
    fn update(&mut self, actual: f64, reference: f64) {
        if !actual.is_finite() || !reference.is_finite() {
            self.mask_difference += usize::from(actual.is_finite() != reference.is_finite());
            return;
        }
        let d = actual - reference;
        self.common += 1;
        self.max_abs = self.max_abs.max(d.abs());
        self.sum_abs += d.abs();
        self.higher += usize::from(d > EPSILON);
        self.lower += usize::from(d < -EPSILON);
        self.flips += usize::from((actual >= 0.5) != (reference >= 0.5));
    }
}

fn raster(dir: &Path, stem: &str, progress: &Progress) -> Result<Delta> {
    let mut native = Layer::open(&dir.join(format!("{stem}.tif")))?;
    let mut reference = Layer::open(&dir.join(format!("reference_{stem}.tif")))?;
    if native.grid != reference.grid {
        return Err("SDMFLOW_COMPARISON_GRID".into());
    }
    let mut out = Delta::default();
    for y in 0..native.grid.height {
        if y % 64 == 0 {
            progress.check()?
        }
        for (&a, &b) in native.row(y)?.iter().zip(reference.row(y)?) {
            out.update(a, b)
        }
    }
    Ok(out)
}

fn vote(values: &[f64], cuts: &[f64]) -> f64 {
    values.iter().zip(cuts).filter(|(x, t)| x >= t).count() as f64 / values.len() as f64
}

// Table replay reads the exact member probabilities already written, never refits a model.
fn table(
    dir: &Path,
    p: &Project,
    b: &Bundle,
    aux: &Comparison,
    progress: &Progress,
) -> Result<[Delta; 2]> {
    let cuts = b.cuts(0.5);
    let mut out = [Delta::default(), Delta::default()];
    let mut rows = csv::Reader::from_path(dir.join("predictions.csv"))?;
    let mut values = Vec::with_capacity(b.selected.len());
    let mut available =
        if p.ensemble_na_rm && rows.headers()?.iter().any(|h| h == "available_members") {
            Some((
                available::Plan::new(p, b)?,
                table::columns(&b.names, rows.headers()?)?,
            ))
        } else {
            None
        };
    for (i, row) in rows.records().enumerate() {
        if i % 1024 == 0 {
            progress.check()?
        }
        let row = row?;
        if let Some((ref mut plan, cols)) = &mut available {
            let x = available::read_scores(&row, cols)?;
            let sums = plan.evaluate(&x, false)?;
            out[0].update(
                sums.committee.unwrap_or(f64::NAN),
                sums.reference_vote.unwrap_or(f64::NAN),
            );
            out[1].update(
                sums.weighted.unwrap_or(f64::NAN),
                sums.reference_weighted.unwrap_or(f64::NAN),
            );
            continue;
        }
        if p.na_rm && b.selected.iter().all(|&j| row.get(j + 1) == Some("")) {
            continue;
        }
        values.clear();
        for &j in &b.selected {
            values.push(
                row.get(j + 1)
                    .ok_or("SDMFLOW_COMPARISON_TABLE")?
                    .parse::<f64>()?,
            );
        }
        out[0].update(vote(&values, &cuts), vote(&values, &aux.cuts));
        if let Some(weights) = b.reference.as_deref().filter(|w| !w.is_empty()) {
            let actual = ensemble::weighted_prediction(&values, weights, true)?;
            let reference = aux
                .rounded
                .iter()
                .zip(&values)
                .map(|(w, v)| w * v)
                .sum::<f64>();
            let diagnostic = if !aux.rounded.is_empty() && (0.0..=1.0).contains(&reference) {
                reference
            } else {
                f64::NAN
            };
            out[1].update(actual, diagnostic);
        }
    }
    Ok(out)
}

pub(super) fn write(
    dir: &Path,
    p: &Project,
    b: &Bundle,
    inputs: &Inputs,
    progress: &Progress,
) -> Result<()> {
    let Some(aux) = &b.comparison else {
        return Ok(());
    };
    let mut w = csv::Writer::from_path(dir.join("projection/ensemble_differences.csv"))?;
    w.write_record([
        "scenario",
        "method",
        "comparison",
        "basis",
        "common",
        "mask_difference",
        "higher",
        "lower",
        "over_tolerance",
        "max_abs_delta",
        "mean_abs_delta",
        "classification_flips_at_0_5",
        "tolerance",
        "status",
    ])?;
    for name in inputs.keys() {
        let folder = dir.join(name);
        let grid = folder.join("layers.json").is_file();
        let results = if grid {
            [
                raster(&folder, "committee", progress)?,
                raster(&folder, "weighted", progress)?,
            ]
        } else {
            table(&folder, p, b, aux, progress)?
        };
        for (i, d) in results.iter().enumerate() {
            let n = d.higher + d.lower;
            let status = if d.mask_difference != 0 {
                "mask_difference"
            } else if d.common == 0 {
                "unavailable"
            } else if n > 0 {
                "different"
            } else {
                "within_tolerance"
            };
            w.serialize((
                name,
                ["EMca", "EMwmean"][i],
                "internal_reference",
                if grid {
                    "published_float32"
                } else {
                    "csv_member_replay"
                },
                d.common,
                d.mask_difference,
                d.higher,
                d.lower,
                n,
                (d.common > 0).then_some(d.max_abs),
                (d.common > 0).then(|| d.sum_abs / d.common as f64),
                d.flips,
                EPSILON,
                status,
            ))?;
        }
    }
    w.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direction_mask_and_classification_are_independent() {
        let mut tally = Delta::default();
        for (a, b) in [
            (0.5, 0.4999999),
            (0.1, 0.9),
            (0.9, 0.8),
            (0., f64::NAN),
            (f64::NAN, f64::NAN),
        ] {
            tally.update(a, b)
        }
        assert_eq!(
            (
                tally.common,
                tally.mask_difference,
                tally.higher,
                tally.lower,
                tally.flips
            ),
            (3, 1, 1, 1, 2)
        );
        assert_eq!(tally.max_abs, 0.8);
    }
}
