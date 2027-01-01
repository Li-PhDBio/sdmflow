//! Reference-only calibration. Keep the version-one ranking and its score
//! stable when recomputing an explicit package-compatible cutoff.
use super::*;

#[derive(Default)]
struct Samples {
    y: Vec<f64>,
    scores: Vec<f64>,
}
impl Samples {
    fn push(&mut self, y: f64, score: f64) -> Result<()> {
        if !matches!(y, 0. | 1.) || !(0.0..=1.0).contains(&score) {
            return Err("SDMFLOW_BAD_EVALUATION_VALUE".into());
        }
        if self.y.len() >= 250_000 {
            return Err("SDMFLOW_REFERENCE_ROW_LIMIT".into());
        }
        self.y.push(y);
        self.scores.push(milli(score));
        Ok(())
    }
    fn both(&self) -> bool {
        self.y.contains(&0.) && self.y.contains(&1.)
    }
}

fn milli(x: f64) -> f64 {
    (x * 1000.).round_ties_even() / 1000.
}

fn read_single(path: &Path, column: &str, progress: &Progress) -> Result<Samples> {
    let mut out = Samples::default();
    let mut reader = csv::Reader::from_path(path)?;
    let pos = |key: &str, h: &csv::StringRecord| {
        h.iter()
            .position(|s| s == key)
            .ok_or("SDMFLOW_BAD_EVALUATION_COLUMN")
    };
    let response = pos("response", reader.headers()?)?;
    let predicted = pos(column, reader.headers()?)?;
    for (i, r) in reader.records().enumerate() {
        if i % 1024 == 0 {
            progress.check()?;
        }
        let row = r?;
        out.push(number(&row, response)?, number(&row, predicted)?)?;
    }
    Ok(out)
}

fn samples(
    file: &Path,
    member: &archive::Member,
    dataset: &str,
    progress: &Progress,
) -> Result<(Samples, Samples)> {
    let mut scored = Samples::default();
    if member.fold == 0 {
        let cal = read_single(
            &file.join("samples.csv"),
            &format!("full_{}", member.algo),
            progress,
        )?;
        if dataset == "evaluation" && file.join("external.csv").is_file() {
            scored = read_single(&file.join("external.csv"), &member.algo, progress)?;
        }
        return Ok((cal, scored));
    }
    let mut cal = Samples::default();
    let path = file.join(format!(
        "folds/RUN{}/{}/predictions.csv",
        member.fold, member.algo
    ));
    // Per-fold archives have already removed buffer rows. Do not reconstruct
    // calibration by subtracting a fold from the full-data records.
    let mut reader = csv::Reader::from_path(path)?;
    for (i, r) in reader.records().enumerate() {
        if i % 1024 == 0 {
            progress.check()?;
        }
        let row = r?;
        let target = match &row[0] {
            "calibration" => &mut cal,
            part if part == dataset => &mut scored,
            _ => continue,
        };
        target.push(number(&row, 3)?, number(&row, 4)?)?;
    }
    Ok((cal, scored))
}

// Package compatibility only. Its closed 101-window grid and last-window
// offset in 0..1000 units differ from the native continuous Boyce estimator.
pub(super) fn boyce(y: &[f64], prediction: &[f64]) -> evaluation::Optimum {
    let mut out = evaluation::Optimum {
        cutoff: None,
        score: None,
    };
    let mut all = Vec::with_capacity(y.len());
    let mut pres = Vec::new();
    for (&label, &p) in y.iter().zip(prediction) {
        let score = p * 1000.;
        all.push(score);
        if label == 1. {
            pres.push(score);
        }
    }
    if pres.is_empty() || all.len() < 2 {
        return out;
    }
    all.sort_unstable_by(f64::total_cmp);
    pres.sort_unstable_by(f64::total_cmp);
    let minimum = all[0];
    let span = all[all.len() - 1] - minimum;
    if span <= 0. {
        return out;
    }
    let width = span / 10.;
    let step = (span - width) / 100.;
    let mut ratios = Vec::with_capacity(101);
    for index in 0..=100 {
        let base = minimum + step * index as f64;
        let lo = if index == 100 { base + 1. } else { base };
        let hi = lo + width;
        let count = |x: &[f64]| x.partition_point(|&s| s <= hi) - x.partition_point(|&s| s < lo);
        let n = count(&all);
        if n == 0 {
            continue;
        }
        let freq = count(&pres) as f64 / pres.len() as f64;
        let ratio = (freq / (n as f64 / all.len() as f64) * 1e10).round_ties_even() / 1e10;
        if ratio < 1. {
            out.cutoff = Some((base + width / 2.).round_ties_even() / 1000.);
        }
        if ratios.last() != Some(&ratio) {
            ratios.push(ratio);
        }
    }
    // Adjacent duplicates are removed against a trailing TRUE sentinel in R.
    if ratios.last() == Some(&1.) {
        ratios.pop();
    }
    let order = (0..ratios.len()).map(|i| i as f64).collect::<Vec<_>>();
    let mut sorted = ratios.clone();
    sorted.sort_unstable_by(f64::total_cmp);
    let ranks = ratios
        .iter()
        .map(|r| {
            (sorted.partition_point(|v| v < r) + sorted.partition_point(|v| v <= r)) as f64 * 0.5
        })
        .collect::<Vec<_>>();
    out.score = evaluation::correlation(&order, &ranks).map(milli);
    out
}

// Keep the pROC tie-breaking and endpoint rules in the same kernel as
// bm_FindOptimStat. Work in thousandths, including half-unit midpoints.
pub(in crate::project) fn roc_cutoff(y: &[f64], scores: &[f64]) -> Result<Option<f64>> {
    use sdmflow_engine::biomod_stats::{evaluate, Request};
    let req = Request {
        metrics: vec!["AUCroc".into()],
        obs: y.iter().copied().map(Some).collect(),
        fit: scores
            .iter()
            .map(|x| Some((x * 1000.).round_ties_even()))
            .collect(),
        ..Request::default()
    };
    let result = evaluate(&req)?;
    let auc = result.results.first().ok_or("SDMFLOW_STATS_RESULT")?;
    Ok(auc.cutoff.map(|v| v / 1000.))
}

pub(in crate::project) fn member_roc_cutoff(
    dir: &Path,
    member: &archive::Member,
    progress: &Progress,
) -> Result<Option<f64>> {
    let (train, _) = samples(dir, member, "calibration", progress)?;
    roc_cutoff(&train.y, &train.scores)
}

pub(in crate::project) fn evaluate(
    dir: &Path,
    member: &archive::Member,
    metric: &str,
    dataset: &str,
    progress: &Progress,
) -> Result<(Option<f64>, Option<f64>)> {
    let (train, test) = samples(dir, member, dataset, progress)?;
    if !train.both() {
        return Ok((None, None));
    }
    if metric == "BOYCE" {
        let c = boyce(&train.y, &train.scores);
        let score = if dataset == "calibration" {
            c.score
        } else if test.both() {
            boyce(&test.y, &test.scores).score
        } else {
            None
        };
        return Ok((score, c.cutoff));
    }
    let opt = evaluation::optimized(&train.y, &train.scores, 100)?;
    let fitted = opt.get(metric).ok_or("SDMFLOW_UNKNOWN_METRIC")?;
    let t = fitted.cutoff;
    if dataset == "calibration" {
        return Ok((fitted.score.map(milli), t));
    }
    if !test.both() {
        return Ok((None, t));
    }
    let value = evaluation::binary(&test.y, &test.scores, t.unwrap_or(0.5))?;
    let score = value
        .raw
        .get(metric)
        .copied()
        .flatten()
        .map(|v| match metric {
            "FAR" | "POFD" => 1. - v,
            "BIAS" => 1. - (1. - v).abs(),
            "OR" => 1. - (1e6 - v).abs(),
            _ => v,
        });
    Ok((score.map(milli), t))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roc_uses_the_first_closest_point_and_exposes_the_nonfinite_endpoint() {
        let y = [0., 1., 0., 1.];
        for (x, expected) in [
            ([0.1, 0.4, 0.6, 0.9], Some(0.25)),
            ([0.001, 0.002, 0.004, 0.012], Some(0.0015)),
            ([0.5; 4], None),
            ([0.9, 0.2, 0.7, 0.3], None),
            ([0.1, 0.1, 0.9, 0.1], None),
        ] {
            assert_eq!(roc_cutoff(&y, &x).unwrap(), expected);
        }
        assert_eq!(
            sdmflow_engine::selection::roc_cutoff(&y, &[0.1, 0.4, 0.6, 0.9]).unwrap(),
            0.75
        );
    }

    #[test]
    fn package_boyce_closed_windows_and_constant_scores() {
        let y = [0., 0., 0., 1., 1., 1., 0., 1.];
        for (v, cut, score) in [
            ([0., 0., 500., 500., 1000., 1000., 0., 500.], 0.050, 1.0),
            ([0., 100., 200., 300., 400., 500., 600., 700.], 0.634, 0.447),
            ([23., 37., 443., 622., 877., 904., 50., 411.], 0.479, 0.316),
        ] {
            let opt = boyce(&y, &v.map(|x| x / 1000.));
            assert_eq!(opt.score, Some(score));
            assert_eq!(opt.cutoff, Some(cut));
        }
        let bad = boyce(&y, &[0.1; 8]);
        assert!(bad.cutoff.is_none() && bad.score.is_none());
    }
}
