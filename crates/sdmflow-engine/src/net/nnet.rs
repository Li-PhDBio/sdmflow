//! Binary ANN for the numeric-response nnet recipe. Sum of weighted squared
//! errors, sigmoid hidden and output units, and a penalty on every coefficient.
use super::{Dense, Network, Result, Standard, TrainingData};
use crate::{options::Parameters, sampling::Sampler};
use serde::{Deserialize, Serialize};

const MAX_COEFFICIENTS: usize = 1000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Summary {
    steps: usize,
    limit: usize,
    objective: f64,
    converged: bool,
}

fn sigmoid(weights: &[f64], x: &[f64]) -> f64 {
    let mut z = weights[0];
    for (w, v) in weights[1..].iter().zip(x) {
        z += w * v;
    }
    if z < -15. {
        0.
    } else if z > 15. {
        1.
    } else {
        1. / (1. + (-z).exp())
    }
}

fn forward(x: &[f64], input: &[f64], output: &[f64], h: &mut [f64]) -> f64 {
    for (unit, w) in h.iter_mut().zip(input.chunks_exact(x.len() + 1)) {
        *unit = sigmoid(w, x);
    }
    sigmoid(output, h)
}

pub(super) fn predict(model: &Network, x: &[f64]) -> f64 {
    let hidden = &model.layers[0];
    let mut state = vec![0.; hidden.units];
    forward(
        &model.scale.transform(x),
        &hidden.coefficients,
        &model.layers[1].coefficients,
        &mut state,
    )
}

struct Problem<'a> {
    data: &'a TrainingData,
    x: Vec<Vec<f64>>,
    hidden: usize,
    decay: f64,
}
impl Problem<'_> {
    fn evaluate(&self, w: &[f64], mut gradient: Option<&mut [f64]>) -> f64 {
        if let Some(g) = gradient.as_mut() {
            for (d, v) in g.iter_mut().zip(w) {
                *d = 2. * self.decay * v;
            }
        }
        let split = w.len() - self.hidden - 1;
        let (input, output) = w.split_at(split);
        let mut h = vec![0.; self.hidden];
        let mut error = 0.;
        for (i, x) in self.x.iter().enumerate() {
            let y = forward(x, input, output, &mut h);
            let residual = y - self.data.labels[i];
            let weight = self.data.weights.as_ref().map_or(1., |v| v[i]);
            error += weight * (residual * residual);
            if let Some(g) = gradient.as_mut() {
                let (before, last) = g.split_at_mut(split);
                let dz = 2. * residual * (y * (1. - y));
                add_gradient(last, &h, dz, weight);
                for (j, row) in before.chunks_exact_mut(x.len() + 1).enumerate() {
                    let dh = dz * output[j + 1] * (h[j] * (1. - h[j]));
                    add_gradient(row, x, dh, weight);
                }
            }
        }
        error + w.iter().map(|v| self.decay * v * v).sum::<f64>()
    }

    fn descend(
        &self,
        w: &[f64],
        d: &[f64],
        current: f64,
        slope: f64,
        next: &mut [f64],
    ) -> Result<Option<(f64, f64)>> {
        if !slope.is_finite() {
            return Err("SDMFLOW_NET_DIVERGED: ANN 搜索方向超出数值范围".into());
        }
        if slope >= 0. {
            return Ok(None);
        }
        let mut step = 1.;
        for _ in 0..64 {
            for ((to, x), v) in next.iter_mut().zip(w).zip(d) {
                *to = x + step * v;
            }
            if next.iter().zip(w).all(|(a, b)| 10. + a == 10. + b) {
                return Ok(None);
            }
            let loss = self.evaluate(next, None);
            if loss.is_finite() && loss <= current + 0.0001 * step * slope {
                return Ok(Some((step, loss)));
            }
            step *= 0.2;
        }
        Err("SDMFLOW_NET_DIVERGED: ANN 回溯搜索未能找到可用步长".into())
    }
}

fn add_gradient(row: &mut [f64], values: &[f64], dz: f64, weight: f64) {
    row[0] += weight * dz;
    for (v, x) in row[1..].iter_mut().zip(values) {
        *v += weight * (dz * x);
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn multiply(h: &[f64], x: &[f64]) -> Vec<f64> {
    h.chunks_exact(x.len()).map(|row| dot(row, x)).collect()
}

// Standard inverse BFGS rank-two update, with a restart if curvature is lost.
fn update(h: &mut [f64], s: &[f64], y: &[f64]) -> bool {
    let denom = dot(s, y);
    if denom <= 0. || !denom.is_finite() {
        return false;
    }
    let hy = multiply(h, y);
    let c = 1. + dot(y, &hy) / denom;
    for (i, row) in h.chunks_exact_mut(s.len()).enumerate() {
        for (j, d) in row.iter_mut().enumerate() {
            *d += (c * s[i] * s[j] - hy[i] * s[j] - s[i] * hy[j]) / denom;
        }
    }
    true
}

fn optimize(problem: &Problem<'_>, w: &mut [f64], limit: usize) -> Result<Summary> {
    let n = w.len();
    let mut h = vec![0.; n * n];
    let mut trial = vec![0.; n];
    let mut grad = vec![0.; n];
    let mut current = problem.evaluate(w, Some(&mut grad));
    let mut age = 0;
    let mut steps = 0;
    let mut converged = false;
    // nnet counts the initial evaluation in maxit and always tries a first step.
    while steps < limit.saturating_sub(1).max(1) {
        if !current.is_finite() || !grad.iter().all(|v| v.is_finite()) {
            return Err("SDMFLOW_NET_DIVERGED: ANN 目标函数或梯度不是有限数值".into());
        }
        if age == 0 {
            h.fill(0.);
            for i in 0..n {
                h[i * (n + 1)] = 1.;
            }
        }
        let mut d = multiply(&h, &grad);
        for v in &mut d {
            *v = -*v;
        }
        let next = problem.descend(w, &d, current, dot(&grad, &d), &mut trial)?;
        let Some((alpha, loss)) = next else {
            if age == 0 {
                converged = true;
                break;
            }
            age = 0;
            continue;
        };
        let small = loss <= 1e-4 || current - loss <= 1e-8 * (current.abs() + 1e-8);
        steps += 1;
        current = loss;
        w.copy_from_slice(&trial);
        if small {
            converged = true;
            break;
        }
        let prev = grad.clone();
        problem.evaluate(w, Some(&mut grad));
        let diff = grad
            .iter()
            .zip(prev)
            .map(|(a, b)| a - b)
            .collect::<Vec<_>>();
        for v in &mut d {
            *v *= alpha;
        }
        age = if age < 2 * n && update(&mut h, &d, &diff) {
            age + 1
        } else {
            0
        };
    }
    Ok(Summary {
        steps,
        limit,
        objective: current,
        converged,
    })
}

pub(super) fn fit(data: &TrainingData, seed: u64, params: &Parameters) -> Result<Network> {
    let p = data.n_features();
    let hidden = params.ann_units;
    let count = (p + 2) * hidden + 1;
    if count > MAX_COEFFICIENTS {
        return Err(format!(
            "SDMFLOW_ANN_MAX_WEIGHTS: {count} > {MAX_COEFFICIENTS}"
        ));
    }
    if data.labels.iter().any(|&y| y != 0. && y != 1.) {
        return Err("SDMFLOW_ANN_NNET_BINARY".into());
    }
    let scale = Standard::learn(&data.features)?;
    let problem = Problem {
        data,
        x: data.features.iter().map(|r| scale.transform(r)).collect(),
        hidden,
        decay: params.decay,
    };
    let mut stream = Sampler::new(seed);
    let mut weights = (0..count)
        .map(|_| {
            let draw = stream.next_u32() as f64;
            -0.7 + 1.4 * (draw.max(0.5) / 4294967296.)
        })
        .collect::<Vec<_>>();
    let report = optimize(&problem, &mut weights, params.epochs.unwrap_or(100))?;
    let output = weights.split_off((p + 1) * hidden);
    Ok(Network {
        scale,
        layers: vec![
            Dense {
                inputs: p,
                units: hidden,
                coefficients: weights,
            },
            Dense {
                inputs: hidden,
                units: 1,
                coefficients: output,
            },
        ],
        linear: false,
        selu: false,
        nnet: Some(report),
    })
}
