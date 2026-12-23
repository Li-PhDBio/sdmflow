use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Parameters {
    pub smoothing: f64,
    pub mars_penalty: f64,
    pub fda_penalty: f64,
    pub maxnet_penalty: f64,
    pub maxent_penalty: f64,
    pub maxent_iterations: usize,
    pub ann_units: usize,
    pub dnn_layers: Vec<usize>,
    pub dnn_activation: String,
    pub dnn_optimizer: String,
    pub dnn_auto_batch: bool,
    pub dnn_sample_sd: bool,
    pub regression_loss: String,
    pub ordinal_method: String,
    pub torch_cpu: bool,
    pub learning_rate: f64,
    pub decay: f64,
    pub batch: usize,
    pub epochs: Option<usize>,
}
impl Default for Parameters {
    fn default() -> Self {
        Self {
            smoothing: 1.,
            mars_penalty: 1.5,
            fda_penalty: 1.5,
            maxnet_penalty: 1.,
            maxent_penalty: 1.,
            maxent_iterations: 500,
            ann_units: 6,
            dnn_layers: vec![16, 8],
            dnn_activation: "tanh".into(),
            dnn_optimizer: "adam".into(),
            dnn_auto_batch: false,
            dnn_sample_sd: false,
            regression_loss: "scaled".into(),
            ordinal_method: "cumulative".into(),
            torch_cpu: false,
            learning_rate: 0.01,
            decay: 0.0005,
            batch: 32,
            epochs: None,
        }
    }
}
impl Parameters {
    pub fn batch_size(&self, deep: bool, rows: usize) -> usize {
        if deep && self.dnn_auto_batch {
            ((rows as f64 * 0.1).round_ties_even() as usize).max(1)
        } else {
            self.batch
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(0.01..=10000.).contains(&self.smoothing)
            || ![self.mars_penalty, self.fda_penalty]
                .iter()
                .all(|v| (0. ..=100.).contains(v))
            || ![self.maxnet_penalty, self.maxent_penalty]
                .iter()
                .all(|v| (0.001..=10000.).contains(v))
            || !(1..=100000).contains(&self.maxent_iterations)
            || !(1..=256).contains(&self.ann_units)
            || !matches!(self.dnn_activation.as_str(), "tanh" | "selu")
            || !matches!(self.dnn_optimizer.as_str(), "adam" | "sgd")
            || !(2..=8).contains(&self.dnn_layers.len())
            || !matches!(self.ordinal_method.as_str(), "cumulative" | "link")
            || !matches!(self.regression_loss.as_str(), "scaled" | "mse")
            || self.dnn_layers.iter().any(|n| !(1..=256).contains(n))
            || !(1e-6..=1.).contains(&self.learning_rate)
            || !(0. ..=10.).contains(&self.decay)
            || !(1..=4096).contains(&self.batch)
            || self.epochs.is_some_and(|n| !(1..=10000).contains(&n))
        {
            return Err("SDMFLOW_INVALID_HYPERPARAMETERS".into());
        }
        Ok(())
    }
    pub fn penalty(&self, algo: &str) -> f64 {
        match algo {
            "GAM" => self.smoothing,
            "MARS" => self.mars_penalty,
            "FDA" => self.fda_penalty,
            _ => 1.,
        }
    }
}
