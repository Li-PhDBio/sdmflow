//! Numerical reference profile for maxnet 0.1.4 with glmnet 4.1-3.
//! The dedicated ENMeval path also supports threshold terms and integer-coded factors.
use super::{classes, dot, softmax, Feature, MaximumEntropy, Parameters, TrainingData};
use crate::enm_partition::profile::{Levels, Scale};
use std::collections::HashSet;
mod regularization;
pub(super) mod solver;

fn terms(fc: &str, limits: &[(f64, f64)], levels: &[(usize, Vec<f64>)]) -> Vec<Feature> {
    let mut out = vec![];
    let continuous: Vec<_> = (0..limits.len())
        .filter(|i| !levels.iter().any(|(j, _)| i == j))
        .collect();
    if fc.contains('L') {
        out.extend(continuous.iter().copied().map(Feature::Linear))
    }
    if fc.contains('Q') {
        out.extend(continuous.iter().copied().map(Feature::Square))
    }
    if fc.contains('H') {
        for &j in &continuous {
            let (lo, hi) = limits[j];
            let knot = |k| lo + (hi - lo) / 49. * k as f64;
            for k in 0..49 {
                out.push(Feature::Window(j, knot(k), hi))
            }
            for k in 1..=49 {
                out.push(Feature::Window(j, lo, if k == 49 { hi } else { knot(k) }))
            }
        }
    }
    // R's seq(..., length=52)[2:50+1] selects positions 3..51 inclusive.
    if fc.contains('T') {
        for &j in &continuous {
            let (lo, hi) = limits[j];
            out.extend((2..=50).map(|k| Feature::Threshold(j, lo + (hi - lo) / 51. * k as f64)));
        }
    }
    for (j, levels) in levels {
        out.extend(levels.iter().map(|&v| Feature::Category(*j, v)));
    }
    // model.matrix places interactions after all main effects, including factors.
    if fc.contains('P') {
        for (i, &col) in continuous.iter().enumerate() {
            for &other in &continuous[i + 1..] {
                out.push(Feature::Product(col, other));
            }
        }
    }
    out
}
fn key(row: &[f64]) -> Vec<u64> {
    row.iter()
        .map(|&v| if v == 0. { 0 } else { v.to_bits() })
        .collect()
}
fn background(data: &TrainingData, add_presences: bool) -> Vec<usize> {
    let mut ids: Vec<_> = (0..data.n_samples())
        .filter(|&i| data.labels[i] == 0.)
        .collect();
    if !add_presences {
        return ids;
    }
    let negatives: HashSet<_> = ids.iter().map(|&i| key(&data.features[i])).collect();
    for (i, x) in data.features.iter().enumerate() {
        if data.labels[i] == 1. && !negatives.contains(&key(x)) {
            ids.push(i)
        }
    }
    ids
}
fn smooth_penalty(fc: &str, n: usize) -> f64 {
    let ys = if fc.contains('P') {
        [2.6, 1.6, 0.9, 0.55, 0.05]
    } else if fc.contains('Q') {
        [1.3, 0.8, 0.5, 0.25, 0.05]
    } else {
        [1., 1., 0.72, 0.2, 0.05]
    };
    let knots = [0, 10, 17, 30, 100];
    for j in 1..knots.len() {
        if n <= knots[j] {
            let f = (n - knots[j - 1]) as f64 / (knots[j] - knots[j - 1]) as f64;
            return ys[j - 1] + (ys[j] - ys[j - 1]) * f;
        }
    }
    ys[4]
}
fn penalty(column: &[f64], positive: &[usize], span: f64, strength: f64, class: char) -> f64 {
    let n = positive.len() as f64;
    let avg = positive.iter().map(|&i| column[i]).sum::<f64>() / n;
    let ss = positive
        .iter()
        .map(|&i| (column[i] - avg).powi(2))
        .sum::<f64>();
    let sd = (ss / (n - 1.)).sqrt();
    let reg = if class == 'H' {
        0.5 * sd.max(1. / n.sqrt())
    } else {
        sd * strength
    };
    (reg / n.sqrt()).max(0.001 * span)
}

pub(super) fn train(
    data: &TrainingData,
    params: &Parameters,
    limits: Vec<(f64, f64)>,
) -> Result<MaximumEntropy, String> {
    if data
        .weights
        .as_ref()
        .is_some_and(|w| w.windows(2).any(|p| p[0] != p[1]))
    {
        return Err("SDMFLOW_MAXNET_WEIGHTS: maxnet 参考路径要求等权样本".into());
    }
    fit(
        data,
        &params.maxnet_features,
        params.maxnet_penalty,
        limits,
        None,
        true,
    )
}

pub(super) fn fit(
    data: &TrainingData,
    requested: &str,
    rm: f64,
    limits: Vec<(f64, f64)>,
    levels: Option<Levels>,
    add_presences: bool,
) -> Result<MaximumEntropy, String> {
    let positive: Vec<_> = (0..data.n_samples())
        .filter(|&i| data.labels[i] == 1.)
        .collect();
    if positive.len() < 2 || data.n_samples() - positive.len() < 2 {
        return Err("SDMFLOW_MAXNET_PATH_DATA: 至少需要两条发生记录和两条原始背景记录".into());
    }
    let bg = background(data, add_presences);
    let mut rows: Vec<_> = (0..data.n_samples()).collect();
    rows.extend(bg.iter().skip(data.n_samples() - positive.len()).copied());
    let mut y = data.labels.clone();
    y.resize(rows.len(), 0.);
    let total = positive.len() as f64 + 100. * bg.len() as f64;
    let weights: Vec<_> = y
        .iter()
        .map(|&v| if v == 1. { 1. / total } else { 100. / total })
        .collect();
    let fc = classes(requested, positive.len(), limits.len());
    let mut terms = terms(fc, &limits, levels.as_deref().unwrap_or_default());
    if levels.is_some() && terms.len() < 2 {
        return Err("SDMFLOW_MAXNET_PATH_TERMS: glmnet 至少需要两个展开后的特征列".into());
    }
    if terms.len().saturating_mul(rows.len()) > 24_000_000 {
        return Err("SDMFLOW_ENTROPY_MEMORY".into());
    }
    let regularization =
        if levels.is_some() && fc.contains('P') && !terms.iter().any(|f| f.class() == 'P') {
            if fc.contains('Q') {
                "Q"
            } else {
                "L"
            }
        } else {
            fc
        };
    let strength = smooth_penalty(regularization, positive.len());
    let mut bounds = Vec::with_capacity(terms.len());
    let mut matrix = Vec::with_capacity(terms.len());
    let mut l1 = Vec::with_capacity(terms.len());
    let mut shifts = Vec::with_capacity(terms.len());
    for feature in &terms {
        let mut x: Vec<_> = rows
            .iter()
            .map(|&i| feature.value(&data.features[i]))
            .collect();
        let (a, b) = x
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        if !a.is_finite() || !b.is_finite() || !(b - a).is_finite() {
            return Err("SDMFLOW_MAXNET_PATH_FEATURE".into());
        }
        let scale = if levels.is_some() {
            regularization::penalty(&x, &positive, b - a, strength, feature.class())
        } else {
            penalty(&x, &positive, b - a, strength, feature.class())
        };
        let mean = dot(&x, &weights);
        for v in &mut x {
            *v -= mean
        }
        if a == b {
            x.fill(0.)
        }
        bounds.push((a, b));
        l1.push(rm * scale);
        shifts.push(mean);
        matrix.push(x);
    }
    if l1.iter().any(|v| !v.is_finite()) {
        return Err("SDMFLOW_MAXNET_PATH_PENALTY".into());
    }
    let schedule = if levels.is_some() {
        regularization::schedule(&mut l1, positive.len(), total)
    } else {
        for v in &mut l1 {
            *v *= positive.len() as f64 / total;
        }
        std::array::from_fn(|n| 10_f64.powf(4. - 4. * n as f64 / (solver::STEPS - 1) as f64))
    };
    if levels.is_some()
        && (schedule.iter().any(|&v| !v.is_finite() || v <= 0.)
            || l1.iter().any(|v| !v.is_finite()))
    {
        return Err("SDMFLOW_MAXNET_PATH_PENALTY: 正则化路径超出有效数值范围".into());
    }
    let solution = solver::solve(&matrix, &y, &weights, &l1, &schedule)?;
    if levels.is_some() {
        for term in &mut terms {
            term.prediction_knots()?;
        }
    }
    let mut linear = vec![0.; bg.len()];
    for (j, ((col, &b), &center)) in matrix.iter().zip(&solution.beta).zip(&shifts).enumerate() {
        if b == 0. {
            continue;
        }
        for (score, &i) in linear.iter_mut().zip(&bg) {
            let v = if levels.is_some() {
                terms[j].value(&data.features[i])
            } else {
                col[i] + center
            };
            *score += b * v
        }
    }
    let mut prob = vec![0.; bg.len()];
    let normalizer = softmax(&linear, &mut prob);
    let offset = -dot(&linear, &prob);
    let enm = levels.map(|levels| Scale {
        alpha: -normalizer,
        entropy: normalizer + offset,
        levels,
    });
    if !offset.is_finite() {
        return Err("SDMFLOW_MAXNET_NOT_FINITE".into());
    }
    Ok(MaximumEntropy {
        limits,
        terms,
        beta: solution.beta,
        offset,
        feature_bounds: Some(bounds),
        enm,
        iterations: solution.passes,
        iteration_limit: solver::LIMIT,
        converged: Some(true),
        restart_count: None,
        final_change: Some(solution.relative_step),
    })
}
