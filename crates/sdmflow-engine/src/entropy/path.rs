//! Numerical reference profile for maxnet 0.1.4 with glmnet 4.1-3.
//! Continuous data, unweighted presences, background augmentation, L/Q/P/H.
use super::{classes, dot, softmax, Feature, MaximumEntropy, Parameters, TrainingData};
use std::collections::HashSet;
pub(super) mod solver;

fn terms(fc: &str, limits: &[(f64, f64)]) -> Vec<Feature> {
    let mut out = vec![];
    let p = limits.len();
    if fc.contains('L') {
        out.extend((0..p).map(Feature::Linear))
    }
    if fc.contains('Q') {
        out.extend((0..p).map(Feature::Square))
    }
    if fc.contains('H') {
        for (j, &(lo, hi)) in limits.iter().enumerate() {
            let knot = |k| lo + (hi - lo) / 49. * k as f64;
            for k in 0..49 {
                out.push(Feature::Window(j, knot(k), hi))
            }
            for k in 1..=49 {
                out.push(Feature::Window(j, lo, if k == 49 { hi } else { knot(k) }))
            }
        }
    }
    if fc.contains('P') {
        for i in 0..p {
            for j in i + 1..p {
                out.push(Feature::Product(i, j))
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
fn background(data: &TrainingData) -> Vec<usize> {
    let mut ids: Vec<_> = (0..data.n_samples())
        .filter(|&i| data.labels[i] == 0.)
        .collect();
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
fn penalty(column: &[f64], positive: &[usize], span: f64, strength: f64, hinge: bool) -> f64 {
    let n = positive.len() as f64;
    let avg = positive.iter().map(|&i| column[i]).sum::<f64>() / n;
    let ss = positive
        .iter()
        .map(|&i| (column[i] - avg).powi(2))
        .sum::<f64>();
    let sd = (ss / (n - 1.)).sqrt();
    let reg = if hinge {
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
    let positive: Vec<_> = (0..data.n_samples())
        .filter(|&i| data.labels[i] == 1.)
        .collect();
    if positive.len() < 2 || data.n_samples() - positive.len() < 2 {
        return Err("SDMFLOW_MAXNET_PATH_DATA: 至少需要两条发生记录和两条原始背景记录".into());
    }
    let bg = background(data);
    let mut rows: Vec<_> = (0..data.n_samples()).collect();
    rows.extend(bg.iter().skip(data.n_samples() - positive.len()).copied());
    let mut y = data.labels.clone();
    y.resize(rows.len(), 0.);
    let total = positive.len() as f64 + 100. * bg.len() as f64;
    let weights: Vec<_> = y
        .iter()
        .map(|&v| if v == 1. { 1. / total } else { 100. / total })
        .collect();
    let fc = classes(&params.maxnet_features, positive.len(), limits.len());
    let terms = terms(fc, &limits);
    if terms.len().saturating_mul(rows.len()) > 24_000_000 {
        return Err("SDMFLOW_ENTROPY_MEMORY".into());
    }
    let strength = smooth_penalty(fc, positive.len());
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
        let scale = penalty(&x, &positive, b - a, strength, feature.class() == 'H');
        let mean = dot(&x, &weights);
        for v in &mut x {
            *v -= mean
        }
        if a == b {
            x.fill(0.)
        }
        bounds.push((a, b));
        l1.push(params.maxnet_penalty * scale * (positive.len() as f64 / total));
        shifts.push(mean);
        matrix.push(x);
    }
    if l1.iter().any(|v| !v.is_finite()) {
        return Err("SDMFLOW_MAXNET_PATH_PENALTY".into());
    }
    let solution = solver::solve(&matrix, &y, &weights, &l1)?;
    let mut linear = vec![0.; bg.len()];
    for ((col, &b), &center) in matrix.iter().zip(&solution.beta).zip(&shifts) {
        if b == 0. {
            continue;
        }
        for (score, &i) in linear.iter_mut().zip(&bg) {
            *score += b * (col[i] + center)
        }
    }
    let mut prob = vec![0.; bg.len()];
    softmax(&linear, &mut prob);
    let offset = -dot(&linear, &prob);
    if !offset.is_finite() {
        return Err("SDMFLOW_MAXNET_NOT_FINITE".into());
    }
    Ok(MaximumEntropy {
        limits,
        terms,
        beta: solution.beta,
        offset,
        feature_bounds: Some(bounds),
        iterations: solution.passes,
        iteration_limit: solver::LIMIT,
        converged: Some(true),
        restart_count: None,
        final_change: Some(solution.relative_step),
    })
}
