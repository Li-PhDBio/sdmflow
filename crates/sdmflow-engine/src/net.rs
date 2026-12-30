use crate::{model_trait::TrainingData, models::Standard};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, String>;

mod nnet;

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
    #[serde(default)]
    selu: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nnet: Option<nnet::Summary>,
}
pub(crate) fn softmax(scores: &mut [f64]) {
    let largest = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut mass = 0.;
    for s in scores.iter_mut() {
        *s = (*s - largest).exp();
        mass += *s;
    }
    for s in scores {
        *s /= mass;
    }
}
pub(crate) fn best_class(scores: &[f64]) -> f64 {
    if scores.iter().any(|s| !s.is_finite()) {
        return f64::NAN;
    }
    scores
        .iter()
        .enumerate()
        .rev()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or(f64::NAN, |(i, _)| i as f64)
}

fn rng(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}
const SELU_SCALE: f64 = 1.0507009873554805;
const SELU_NEG: f64 = 1.7580993408473766;
impl Dense {
    fn apply(&self, values: &[f64], next: &mut [f64], last: bool, linear: bool, selu: bool) {
        for (row, y) in self.coefficients.chunks_exact(self.inputs + 1).zip(next) {
            let z = row[0] + row[1..].iter().zip(values).map(|(a, b)| a * b).sum::<f64>();
            *y = if last && linear {
                z
            } else if last {
                1. / (1. + (-z).exp())
            } else if selu {
                if z > 0. {
                    SELU_SCALE * z
                } else {
                    SELU_NEG * z.exp_m1()
                }
            } else {
                z.tanh()
            };
        }
    }
}
impl Network {
    pub fn nnet_diagnostic(&self) -> Option<serde_json::Value> {
        self.nnet.as_ref().map(|summary| serde_json::json!(summary))
    }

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
                self.linear || layer.units > 1,
                self.selu,
            );
        }
        let final_layer = &mut states[self.layers.len()];
        if final_layer.len() > 1 {
            softmax(final_layer);
            best_class(final_layer)
        } else {
            final_layer[0]
        }
    }
    pub fn predict(&self, row: &[f64]) -> f64 {
        if row.len() != self.scale.mean.len() {
            return f64::NAN;
        }
        if self.nnet.is_some() {
            return nnet::predict(self, row);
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
        seed: u64,
        params: &crate::options::Parameters,
        linear: bool,
    ) -> Result<Self> {
        Self::fit_outputs(data, deep, seed, params, linear, 1)
    }

    pub(crate) fn fit_outputs(
        data: &TrainingData,
        deep: bool,
        mut seed: u64,
        params: &crate::options::Parameters,
        linear: bool,
        outputs: usize,
    ) -> Result<Self> {
        params.validate()?;
        if !deep && params.ann_optimizer == "nnet" {
            if linear || outputs != 1 {
                return Err("SDMFLOW_ANN_NNET_BINARY".into());
            }
            return nnet::fit(data, seed, params);
        }
        let p = data.n_features();
        let n = data.n_samples();
        let mut dims = vec![p];
        if deep {
            dims.extend_from_slice(&params.dnn_layers);
        } else {
            dims.push(params.ann_units)
        }
        dims.push(outputs);
        seed = seed.max(1);
        let mut layers = vec![];
        let mut tensor =
            (deep && params.torch_cpu).then(|| crate::sampling::Sampler::tensor_cpu(seed));
        for pair in dims.windows(2) {
            let (inputs, units) = (pair[0], pair[1]);
            let limit = (6. / (inputs + units) as f64).sqrt();
            let mut coefficients = vec![0.; (inputs + 1) * units];
            for row in coefficients.chunks_exact_mut(inputs + 1) {
                for v in &mut row[1..] {
                    *v = if let Some(rng) = &mut tensor {
                        rng.uniform_fan_in(inputs)
                    } else {
                        limit * (2. * (rng(&mut seed) >> 11) as f64 / 9007199254740992. - 1.)
                    };
                }
            }
            if let Some(rng) = &mut tensor {
                for row in coefficients.chunks_exact_mut(inputs + 1) {
                    row[0] = rng.uniform_fan_in(inputs);
                }
            }
            layers.push(Dense {
                inputs,
                units,
                coefficients,
            });
        }
        let mut scale = Standard::learn(&data.features)?;
        if deep && params.dnn_sample_sd {
            if n < 2 {
                return Err("SDMFLOW_DNN_SAMPLE_SIZE".into());
            }
            let adjust = (n as f64 / (n - 1) as f64).sqrt();
            for sd in &mut scale.sd {
                *sd *= adjust;
            }
        }
        let sgd = deep && params.dnn_optimizer == "sgd";
        let mut model = Self {
            selu: deep && params.dnn_activation == "selu",
            nnet: None,
            scale,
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
        for epoch in 0..iter {
            if let Some(rng) = &mut tensor {
                rng.permutation(&mut order);
            } else {
                for i in (1..n).rev() {
                    order.swap(i, rng(&mut seed) as usize % (i + 1));
                }
            }
            for batch in order.chunks(params.batch_size(deep, n)) {
                step += 1;
                for row in &mut grad {
                    row.fill(0.);
                }
                let mut total = 0.;
                for &idx in batch {
                    let pred = model.pass(&data.features[idx], &mut state);
                    if !pred.is_finite()
                        || (linear
                            && params.torch_cpu
                            && (pred - data.labels[idx]).abs() > (f32::MAX as f64).sqrt())
                    {
                        return Err(format!("SDMFLOW_NET_DIVERGED: 第 {} 轮预测或损失超出数值范围，请降低学习率或检查响应值",epoch+1));
                    }
                    let weight = data.weights.as_ref().map_or(1., |w| w[idx]);
                    total += weight;
                    let last = model.layers.len();
                    if outputs > 1 {
                        for j in 0..outputs {
                            delta[last][j] =
                                (state[last][j] - f64::from(data.labels[idx] == j as f64)) * weight;
                        }
                    } else {
                        delta[last][0] = (pred - data.labels[idx]) * weight;
                    }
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
                                *d *= if model.selu {
                                    if y > 0. {
                                        SELU_SCALE
                                    } else {
                                        y + SELU_NEG
                                    }
                                } else {
                                    1. - y * y
                                }
                            }
                        }
                    }
                }
                let rate = params.learning_rate * (1. - 0.999f64.powi(step)).sqrt()
                    / (1. - 0.9f64.powi(step));
                let eps = if tensor.is_some() {
                    1e-8 * (1. - 0.999f64.powi(step)).sqrt()
                } else {
                    1e-8
                };
                for (i, layer) in model.layers.iter_mut().enumerate() {
                    for (j, param) in layer.coefficients.iter_mut().enumerate() {
                        let decay = if j % (layer.inputs + 1) == 0 {
                            0.
                        } else {
                            params.decay
                        };
                        let g = grad[i][j] / total * if linear { 2. } else { 1. } + decay * *param;
                        if !g.is_finite() || (!sgd && !(g * g).is_finite()) {
                            return Err(format!(
                                "SDMFLOW_NET_DIVERGED: 第 {} 轮梯度非有限，请降低学习率",
                                epoch + 1
                            ));
                        }
                        if sgd {
                            *param -= params.learning_rate * g;
                        } else {
                            first[i][j] = 0.9 * first[i][j] + 0.1 * g;
                            second[i][j] = 0.999 * second[i][j] + 0.001 * g * g;
                            *param -= rate * first[i][j] / (second[i][j].sqrt() + eps);
                        }
                        if !param.is_finite()
                            || (deep && params.torch_cpu && param.abs() > f32::MAX as f64)
                        {
                            return Err(format!("SDMFLOW_NET_DIVERGED: 第 {} 轮更新失败，请降低学习率或检查响应值范围",epoch+1));
                        }
                    }
                }
            }
        }
        Ok(model)
    }
}
