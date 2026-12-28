use crate::model_trait::TrainingData;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Debug)]
enum Feature {
    Linear(usize),
    Square(usize),
    Product(usize, usize),
    Hinge(usize, f64, bool),
}
impl Feature {
    fn value(&self, x: &[f64]) -> f64 {
        match *self {
            Self::Linear(j) => x[j],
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
    iterations: usize,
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

impl MaximumEntropy {
    pub fn train(data: &TrainingData, multiplier: f64) -> Result<Self, String> {
        let n = data.n_samples();
        let p = data.n_features();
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
        let presences = data.labels.iter().filter(|&&v| v == 1.).count();
        let mut terms = Vec::new();
        for j in 0..p {
            terms.push(Feature::Linear(j));
            if presences >= 10 {
                terms.push(Feature::Square(j))
            }
            if presences >= 80 {
                for k in 0..j {
                    terms.push(Feature::Product(j, k))
                }
            }
            if presences >= 15 {
                for i in 1..12 {
                    terms.push(Feature::Hinge(j, i as f64 / 12., true));
                    terms.push(Feature::Hinge(j, i as f64 / 12., false));
                }
            }
        }
        if terms.len() * n > 24_000_000 {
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
        let mut converged = false;
        let mut final_change = None;
        for iter in 0..600 {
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
            let mut change = 0f64;
            for i in 0..beta.len() {
                change = change.max((beta[i] - next[i]).abs());
                probe[i] = next[i] + (momentum - 1.) / t * (next[i] - beta[i]);
            }
            beta = next;
            momentum = t;
            if !change.is_finite() || beta.iter().any(|v| !v.is_finite()) {
                return Err("SDMFLOW_MAXNET_NOT_FINITE".into());
            }
            final_change = Some(change);
            if change < 1e-6 && iter > 20 {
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
            iterations,
            converged: Some(converged),
            final_change,
        })
    }
    pub fn convergence(&self) -> (usize, Option<bool>, Option<f64>) {
        (
            self.iterations,
            self.converged.or((self.iterations < 600).then_some(true)),
            self.final_change,
        )
    }
    pub fn predict(&self, row: &[f64]) -> f64 {
        if row.len() != self.limits.len() {
            return f64::NAN;
        }
        let x = scaled(row, &self.limits);
        let z = self.offset
            + self
                .terms
                .iter()
                .zip(&self.beta)
                .filter(|(_, b)| **b != 0.)
                .map(|(t, b)| t.value(&x) * b)
                .sum::<f64>();
        1. / (1. + (-z).exp())
    }
}
