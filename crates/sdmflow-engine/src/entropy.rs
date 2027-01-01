use crate::model_trait::TrainingData;
use crate::options::{Parameters, MAXNET_FEATURE_ORDER};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Debug)]
enum Feature {
    Window(usize, f64, f64),
    Linear(usize),
    Square(usize),
    Product(usize, usize),
    Hinge(usize, f64, bool),
    Threshold(usize, f64),
    Category(usize, f64),
}
impl Feature {
    fn class(&self) -> char {
        match self {
            Self::Linear(_) => 'L',
            Self::Threshold(..) => 'T',
            Self::Category(..) => 'C',
            Self::Square(_) => 'Q',
            Self::Product(..) => 'P',
            Self::Window(..) | Self::Hinge(..) => 'H',
        }
    }

    fn value(&self, x: &[f64]) -> f64 {
        match *self {
            Self::Window(j, a, b) => ((x[j] - a) / (b - a)).clamp(0., 1.),
            Self::Linear(j) => x[j],
            Self::Threshold(j, k) => f64::from(x[j] >= k),
            Self::Category(j, category) => f64::from(x[j] == category),
            Self::Square(j) => x[j] * x[j],
            Self::Product(a, b) => x[a] * x[b],
            Self::Hinge(j, k, true) => (x[j] - k).max(0.) / (1. - k),
            Self::Hinge(j, k, false) => (k - x[j]).max(0.) / k,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct MaximumEntropy {
    limits: Vec<(f64, f64)>,
    terms: Vec<Feature>,
    beta: Vec<f64>,
    offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    enm: Option<crate::enm_partition::profile::Scale>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    feature_bounds: Option<Vec<(f64, f64)>>,
    iterations: usize,
    #[serde(
        default = "crate::options::default_maxnet_iterations",
        skip_serializing_if = "crate::options::is_default_maxnet_iterations"
    )]
    iteration_limit: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restart_count: Option<usize>,
    #[serde(default)]
    converged: Option<bool>,
    #[serde(default)]
    final_change: Option<f64>,
}
fn scaled(v: &[f64], bounds: &[(f64, f64)]) -> Vec<f64> {
    v.iter()
        .zip(bounds)
        .map(|(x, (l, h))| ((x - l) / (h - l)).clamp(0., 1.))
        .collect()
}
fn softmax(logits: &[f64], out: &mut [f64]) -> f64 {
    let high = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    for (p, &z) in out.iter_mut().zip(logits) {
        *p = (z - high).exp()
    }
    let total = out.iter().sum::<f64>();
    for p in out {
        *p /= total;
    }
    high + total.ln()
}
fn dot(x: &[f64], y: &[f64]) -> f64 {
    x.iter().zip(y).map(|(a, b)| a * b).sum()
}
fn multiply(matrix: &[Vec<f64>], beta: &[f64], logits: &mut [f64]) {
    logits.fill(0.);
    for (col, &b) in matrix.iter().zip(beta) {
        if b != 0. {
            for (z, &f) in logits.iter_mut().zip(col) {
                *z += f * b
            }
        }
    }
}

// O'Donoghue & Candes, Adaptive Restart for Accelerated Gradient Schemes,
// Eq. (12), doi:10.1007/s10208-013-9150-3. No second objective evaluation.
fn restart_needed(probe: &[f64], next: &[f64], beta: &[f64]) -> bool {
    probe
        .iter()
        .zip(next)
        .zip(beta)
        .map(|((&y, &x), &old)| (y - x) * (x - old))
        .sum::<f64>()
        > 0.
}

// "auto" uses the positive count of this training partition only.
fn classes(requested: &str, presences: usize, predictors: usize) -> &str {
    if requested != "auto" {
        return requested;
    }
    match presences {
        0..=9 => "L",
        10..=14 => "LQ",
        80.. if predictors >= 2 => "LQPH",
        _ => "LQH",
    }
}

fn terms_for(classes: &str, predictors: usize) -> Vec<Feature> {
    // Preserve the exact historical per-variable order used by the solver.
    let mut terms = Vec::new();
    for j in 0..predictors {
        if classes.contains('L') {
            terms.push(Feature::Linear(j));
        }
        if classes.contains('Q') {
            terms.push(Feature::Square(j));
        }
        if classes.contains('P') {
            terms.extend((0..j).map(|k| Feature::Product(j, k)));
        }
        if classes.contains('H') {
            for knot in 1..12 {
                let position = knot as f64 / 12.;
                terms.push(Feature::Hinge(j, position, true));
                terms.push(Feature::Hinge(j, position, false));
            }
        }
    }
    terms
}

mod enm;
mod path;
impl MaximumEntropy {
    pub fn is_glmnet_path(&self) -> bool {
        self.feature_bounds.is_some()
    }
    pub(crate) fn train(data: &TrainingData, params: &Parameters) -> Result<Self, String> {
        let n = data.n_samples();
        let p = data.n_features();
        params.check_maxnet_predictors(p)?;
        let multiplier = params.maxnet_penalty;
        let iteration_limit = params.maxnet_iterations;
        let adaptive_restart = params.maxnet_restart;
        if !multiplier.is_finite() || multiplier <= 0. {
            return Err("SDMFLOW_BAD_MAXNET_PENALTY".into());
        }
        let limits = (0..p)
            .map(|j| {
                data.features
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), r| {
                        (a.min(r[j]), b.max(r[j]))
                    })
            })
            .collect::<Vec<_>>();
        if limits.iter().any(|(a, b)| a >= b) {
            return Err("SDMFLOW_CONSTANT_FEATURE".into());
        }
        if params.maxnet_solver == "glmnet" {
            return path::train(data, params, limits);
        }
        let presences = data.labels.iter().filter(|&&v| v == 1.).count();
        let selected = classes(&params.maxnet_features, presences, p);
        let terms = terms_for(selected, p);
        if terms.len().saturating_mul(n) > 24_000_000 {
            return Err("SDMFLOW_ENTROPY_MEMORY".into());
        }
        let xs = data
            .features
            .iter()
            .map(|v| scaled(v, &limits))
            .collect::<Vec<_>>();
        let cols = terms
            .iter()
            .map(|t| xs.iter().map(|x| t.value(x)).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let weights: Vec<_> = (0..n)
            .map(|i| data.labels[i] * data.weights.as_ref().map_or(1., |w| w[i]))
            .collect();
        let mass = weights.iter().sum::<f64>();
        let means: Vec<_> = cols.iter().map(|col| dot(col, &weights) / mass).collect();
        let penalty: Vec<_> = cols
            .iter()
            .zip(&means)
            .zip(&terms)
            .map(|((col, &avg), t)| {
                let sd = (col
                    .iter()
                    .zip(&weights)
                    .map(|(&v, w)| w * (v - avg).powi(2))
                    .sum::<f64>()
                    / mass)
                    .sqrt();
                let strength = match t {
                    Feature::Hinge(..) => 0.5,
                    Feature::Product(..) => 0.3,
                    _ => 0.2,
                };
                multiplier * (strength * sd / ((presences - 1).max(1) as f64).sqrt()).max(0.001)
            })
            .collect();
        let mut beta = vec![0.; terms.len()];
        let mut probe = beta.clone();
        let mut logits = vec![0.; n];
        let mut probabilities = logits.clone();
        let mut step = 1.;
        let mut momentum = 1f64;
        let mut iterations = 0;
        let mut restarts = 0;
        let mut converged = false;
        let mut final_change = None;
        for iter in 0..iteration_limit {
            iterations = iter + 1;
            multiply(&cols, &probe, &mut logits);
            let value = softmax(&logits, &mut probabilities) - dot(&means, &probe);
            let grad = cols
                .iter()
                .zip(&means)
                .map(|(v, m)| dot(v, &probabilities) - m)
                .collect::<Vec<_>>();
            let next = loop {
                let proposed = probe
                    .iter()
                    .zip(&grad)
                    .zip(&penalty)
                    .map(|((&b, g), &l)| {
                        let v = b - step * g;
                        v.signum() * (v.abs() - step * l).max(0.)
                    })
                    .collect::<Vec<_>>();
                multiply(&cols, &proposed, &mut logits);
                let new_value = softmax(&logits, &mut probabilities) - dot(&means, &proposed);
                let upper = value
                    + proposed
                        .iter()
                        .zip(&probe)
                        .zip(&grad)
                        .map(|((&b, &v), g)| (b - v) * g + 0.5 * (b - v).powi(2) / step)
                        .sum::<f64>();
                if new_value <= upper + 1e-12 {
                    break proposed;
                }
                step *= 0.5;
                if step < 1e-12 {
                    return Err("SDMFLOW_MAXNET_STEP".into());
                }
            };
            let t = (1. + (1. + 4. * momentum * momentum).sqrt()) / 2.;
            let restart = adaptive_restart && restart_needed(&probe, &next, &beta);
            let mut change = 0f64;
            for i in 0..beta.len() {
                change = change.max((beta[i] - next[i]).abs());
                probe[i] = if restart {
                    next[i]
                } else {
                    next[i] + (momentum - 1.) / t * (next[i] - beta[i])
                };
            }
            beta = next;
            momentum = if restart { 1. } else { t };
            restarts += usize::from(restart);
            if !change.is_finite() || beta.iter().any(|v| !v.is_finite()) {
                return Err("SDMFLOW_MAXNET_NOT_FINITE".into());
            }
            final_change = Some(change);
            if change < crate::options::MAXNET_TOLERANCE && iter > 20 {
                converged = true;
                break;
            }
            step = (step * 1.035).min(100.);
        }
        multiply(&cols, &beta, &mut logits);
        softmax(&logits, &mut probabilities);
        let offset = -dot(&probabilities, &logits);
        if !offset.is_finite() {
            return Err("SDMFLOW_MAXNET_NOT_FINITE".into());
        }
        Ok(Self {
            terms,
            limits,
            beta,
            offset,
            feature_bounds: None,
            enm: None,
            iterations,
            iteration_limit,
            restart_count: adaptive_restart.then_some(restarts),
            converged: Some(converged),
            final_change,
        })
    }
    pub fn feature_classes(&self) -> String {
        let order = if self.enm.is_some() {
            "LQHPTC"
        } else {
            MAXNET_FEATURE_ORDER
        };
        order
            .chars()
            .filter(|&class| self.terms.iter().any(|t| t.class() == class))
            .collect()
    }

    pub fn feature_count(&self) -> usize {
        self.terms.len()
    }

    pub fn restart_count(&self) -> Option<usize> {
        self.restart_count
    }
    pub fn iteration_limit(&self) -> usize {
        self.iteration_limit
    }
    pub fn convergence(&self) -> (usize, Option<bool>, Option<f64>) {
        // Older files may have no stopping record. Iteration count alone is not a certificate.
        (self.iterations, self.converged, self.final_change)
    }
    pub(crate) fn coefficients(&self) -> &[f64] {
        &self.beta
    }

    // The additive intercept cancels when the raw intensity is normalized.
    // Never invert a rounded logistic prediction to recover this value.
    pub(crate) fn log_raw(&self, row: &[f64]) -> f64 {
        if row.len() != self.limits.len() {
            return f64::NAN;
        }
        if let Some(ranges) = &self.feature_bounds {
            if ranges.len() != self.terms.len() || self.beta.len() != self.terms.len() {
                return f64::NAN;
            }
            let x: Vec<_> = row
                .iter()
                .zip(&self.limits)
                .map(|(&x, &(lo, hi))| x.clamp(lo, hi))
                .collect();
            return self.offset
                + self
                    .terms
                    .iter()
                    .zip(&self.beta)
                    .zip(ranges)
                    .filter(|((_, b), _)| **b != 0.)
                    .map(|((t, &b), &(lo, hi))| b * t.value(&x).clamp(lo, hi))
                    .sum::<f64>();
        }
        let x = scaled(row, &self.limits);
        self.offset
            + self
                .terms
                .iter()
                .zip(&self.beta)
                .filter(|(_, b)| **b != 0.)
                .map(|(t, b)| t.value(&x) * b)
                .sum::<f64>()
    }
    pub fn predict(&self, row: &[f64]) -> f64 {
        let z = self.log_raw(row);
        1. / (1. + (-z).exp())
    }
}
