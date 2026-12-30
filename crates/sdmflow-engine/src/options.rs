use serde::{Deserialize, Serialize};

pub const DEFAULT_MAXNET_ITERATIONS: usize = 600;
pub const MIN_MAXNET_ITERATIONS: usize = 50;
pub const MAX_MAXNET_ITERATIONS: usize = 20_000;
pub const MAXNET_TOLERANCE: f64 = 1e-6;
pub(crate) const MAXNET_FEATURE_ORDER: &str = "LQPH";

fn is_adam(name: &str) -> bool {
    name == "adam"
}
fn native_maxnet(name: &str) -> bool {
    name == "native"
}

fn auto_features(features: &str) -> bool {
    features == "auto"
}

pub(crate) fn default_maxnet_iterations() -> usize {
    DEFAULT_MAXNET_ITERATIONS
}

pub(crate) fn is_default_maxnet_iterations(limit: &usize) -> bool {
    *limit == DEFAULT_MAXNET_ITERATIONS
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Parameters {
    pub smoothing: f64,
    pub mars_penalty: f64,
    pub fda_penalty: f64,
    #[serde(skip_serializing_if = "native_maxnet")]
    pub maxnet_solver: String,
    pub maxnet_penalty: f64,
    #[serde(skip_serializing_if = "auto_features")]
    pub maxnet_features: String,
    #[serde(skip_serializing_if = "is_default_maxnet_iterations")]
    pub maxnet_iterations: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub maxnet_restart: bool,
    pub maxent_penalty: f64,
    pub maxent_iterations: usize,
    #[serde(skip_serializing_if = "is_adam")]
    pub ann_optimizer: String,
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
            maxnet_solver: "native".into(),
            maxnet_penalty: 1.,
            maxnet_features: "auto".into(),
            maxnet_iterations: DEFAULT_MAXNET_ITERATIONS,
            maxnet_restart: false,
            maxent_penalty: 1.,
            maxent_iterations: 500,
            ann_optimizer: "adam".into(),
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
    pub fn check_maxnet_predictors(&self, predictors: usize) -> Result<(), String> {
        if predictors < 2 && self.maxnet_features.contains('P') {
            return Err("SDMFLOW_MAXNET_PRODUCT: MAXNET 的 P 乘积特征至少需要两个预测变量".into());
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.maxnet_solver.as_str(), "native" | "glmnet") {
            return Err("SDMFLOW_MAXNET_SOLVER: 请选择 native 或 glmnet".into());
        }
        let classes = self.maxnet_features.as_str();
        if !auto_features(classes)
            && (classes.is_empty()
                || classes.len() > MAXNET_FEATURE_ORDER.len()
                || !MAXNET_FEATURE_ORDER
                    .chars()
                    .filter(|&c| classes.contains(c))
                    .eq(classes.chars()))
        {
            return Err("SDMFLOW_MAXNET_FEATURES: maxnet_features 需为 auto 或按 LQPH 顺序、不重复的大写特征组合".into());
        }
        if !(MIN_MAXNET_ITERATIONS..=MAX_MAXNET_ITERATIONS).contains(&self.maxnet_iterations) {
            return Err(format!(
                "SDMFLOW_MAXNET_ITERATIONS: maxnet_iterations 必须是 {MIN_MAXNET_ITERATIONS} 至 {MAX_MAXNET_ITERATIONS} 的整数"
            ));
        }
        if !(0.01..=10000.).contains(&self.smoothing)
            || ![self.mars_penalty, self.fda_penalty]
                .iter()
                .all(|v| (0. ..=100.).contains(v))
            || ![self.maxnet_penalty, self.maxent_penalty]
                .iter()
                .all(|v| (0.001..=10000.).contains(v))
            || !(1..=100000).contains(&self.maxent_iterations)
            || !matches!(self.ann_optimizer.as_str(), "adam" | "nnet")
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
