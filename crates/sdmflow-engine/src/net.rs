use crate::{model_trait::TrainingData, models::Standard};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Dense {
    inputs: usize,
    units: usize,
    coefficients: Vec<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Network {
    scale: Standard,
    layers: Vec<Dense>,
    #[serde(default)]
    linear: bool,
}
fn rng(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}
impl Dense {
    fn apply(&self, values: &[f64], next: &mut [f64], last: bool, linear: bool) {
        for (row, y) in self.coefficients.chunks_exact(self.inputs + 1).zip(next) {
            let z = row[0] + row[1..].iter().zip(values).map(|(a, b)| a * b).sum::<f64>();
            *y = if last && linear {
                z
            } else if last {
                1. / (1. + (-z).exp())
            } else {
                z.tanh()
            };
        }
    }
}
impl Network {
    fn state(&self) -> Vec<Vec<f64>> {
        let mut result = vec![vec![0.; self.scale.mean.len()]];
        for layer in &self.layers {
            result.push(vec![0.; layer.units]);
        }
        result
    }
    fn pass(&self, row: &[f64], states: &mut [Vec<f64>]) -> f64 {
        for i in 0..row.len() {
            states[0][i] = (row[i] - self.scale.mean[i]) / self.scale.sd[i]
        }
        for (i, layer) in self.layers.iter().enumerate() {
            let (left, right) = states.split_at_mut(i + 1);
            layer.apply(
                &left[i],
                &mut right[0],
                i + 1 == self.layers.len(),
                self.linear,
            );
        }
        states[self.layers.len()][0]
    }
    pub fn predict(&self, row: &[f64]) -> f64 {
        if row.len() != self.scale.mean.len() {
            return f64::NAN;
        }
        self.pass(row, &mut self.state())
    }
    pub fn train(
        data: &TrainingData,
        deep: bool,
        seed: u64,
        params: &crate::options::Parameters,
    ) -> Result<Self> {
        Self::fit(data, deep, seed, params, false)
    }
    pub(crate) fn fit(
        data: &TrainingData,
        deep: bool,
        mut seed: u64,
        params: &crate::options::Parameters,
        linear: bool,
    ) -> Result<Self> {
        params.validate()?;
        let p = data.n_features();
        let n = data.n_samples();
        let mut dims = vec![p];
        if deep {
            dims.extend_from_slice(&params.dnn_layers);
        } else {
            dims.push(params.ann_units)
        }
        dims.push(1);
        seed = seed.max(1);
        let mut layers = vec![];
        for pair in dims.windows(2) {
            let (inputs, units) = (pair[0], pair[1]);
            let limit = (6. / (inputs + units) as f64).sqrt();
            let mut coefficients = vec![0.; (inputs + 1) * units];
            for row in coefficients.chunks_exact_mut(inputs + 1) {
                for v in &mut row[1..] {
                    *v = limit * (2. * (rng(&mut seed) >> 11) as f64 / 9007199254740992. - 1.);
                }
            }
            layers.push(Dense {
                inputs,
                units,
                coefficients,
            });
        }
        let mut model = Self {
            scale: Standard::learn(&data.features)?,
            layers,
            linear,
        };
        let mut state = model.state();
        let mut delta = state.clone();
        let mut grad: Vec<Vec<f64>> = model
            .layers
            .iter()
            .map(|l| vec![0.; l.coefficients.len()])
            .collect();
        let mut first = grad.clone();
        let mut second = grad.clone();
        let mut order = (0..n).collect::<Vec<_>>();
        let mut step = 0i32;
        let iter = params.epochs.unwrap_or(if n < 300 { 250 } else { 80 });
        for _ in 0..iter {
            for i in (1..n).rev() {
                order.swap(i, rng(&mut seed) as usize % (i + 1))
            }
            for batch in order.chunks(params.batch) {
                step += 1;
                for row in &mut grad {
                    row.fill(0.);
                }
                let mut total = 0.;
                for &idx in batch {
                    let pred = model.pass(&data.features[idx], &mut state);
                    let weight = data.weights.as_ref().map_or(1., |w| w[idx]);
                    total += weight;
                    delta[model.layers.len()][0] = (pred - data.labels[idx]) * weight;
                    for layer_id in (0..model.layers.len()).rev() {
                        let layer = &model.layers[layer_id];
                        let stride = layer.inputs + 1;
                        let values = &state[layer_id];
                        let (before, after) = delta.split_at_mut(layer_id + 1);
                        let previous = &mut before[layer_id];
                        previous.fill(0.);
                        for (j, &dz) in after[0].iter().enumerate() {
                            let offset = j * stride;
                            grad[layer_id][offset] += dz;
                            for k in 0..layer.inputs {
                                grad[layer_id][offset + k + 1] += dz * values[k];
                                previous[k] += layer.coefficients[offset + k + 1] * dz;
                            }
                        }
                        if layer_id > 0 {
                            for (d, &y) in previous.iter_mut().zip(values) {
                                *d *= 1. - y * y
                            }
                        }
                    }
                }
                let rate = params.learning_rate * (1. - 0.999f64.powi(step)).sqrt()
                    / (1. - 0.9f64.powi(step));
                for (i, layer) in model.layers.iter_mut().enumerate() {
                    for (j, param) in layer.coefficients.iter_mut().enumerate() {
                        let decay = if j % (layer.inputs + 1) == 0 {
                            0.
                        } else {
                            params.decay
                        };
                        let g = grad[i][j] / total * if linear { 2. } else { 1. } + decay * *param;
                        first[i][j] = 0.9 * first[i][j] + 0.1 * g;
                        second[i][j] = 0.999 * second[i][j] + 0.001 * g * g;
                        *param -= rate * first[i][j] / (second[i][j].sqrt() + 1e-8);
                        if !param.is_finite() {
                            return Err("SDMFLOW_NET_DIVERGED".into());
                        }
                    }
                }
            }
        }
        Ok(model)
    }
}
