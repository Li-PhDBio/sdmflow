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

/// Within-training model selection. Defaults preserve the old unselected GLM path.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GlmTuning {
    #[serde(alias = "do.formula")]
    pub do_formula: bool,
    #[serde(alias = "do.stepAIC")]
    pub do_step_aic: bool,
    #[serde(alias = "metric.AIC")]
    pub metric_aic: String,
    #[serde(alias = "metric.eval")]
    pub metric_eval: String,
}

impl Default for GlmTuning {
    fn default() -> Self {
        Self {
            do_formula: false,
            do_step_aic: false,
            metric_aic: "AIC".into(),
            metric_eval: "auto".into(),
        }
    }
}
impl GlmTuning {
    fn validate(&self) -> Result<(), String> {
        if !self.do_formula && !self.do_step_aic {
            return Err(
                "SDMFLOW_GLM_TUNING: 请启用公式搜索或逐步筛选，均不启用时移除 glm_tuning".into(),
            );
        }
        if !matches!(self.metric_aic.as_str(), "AIC" | "BIC" | "BIC_n") {
            return Err("SDMFLOW_GLM_CRITERION: 可选 AIC、BIC 或 BIC_n".into());
        }
        if !matches!(
            self.metric_eval.as_str(),
            "auto" | "TSS" | "AUCroc" | "ROC" | "RMSE" | "Rsquared"
        ) {
            return Err("SDMFLOW_GLM_METRIC: 不支持的公式选择指标".into());
        }
        Ok(())
    }
    pub fn validate_for(&self, response: &str, formula: &str) -> Result<(), String> {
        self.validate()?;
        let binary = matches!(response, "presence" | "binary");
        if !binary && !matches!(response, "count" | "abundance") {
            return Err(
                "SDMFLOW_GLM_FAMILY: 公式搜索和逐步筛选支持二元、存在点、计数和连续丰度".into(),
            );
        }
        if !self.do_formula && !matches!(formula, "simple" | "quadratic" | "polynomial") {
            return Err("SDMFLOW_GLM_SCOPE: GLM 的逐步筛选不支持平滑上界".into());
        }
        let metric = self.metric_eval.as_str();
        if self.do_formula
            && metric != "auto"
            && binary != matches!(metric, "TSS" | "ROC" | "AUCroc")
        {
            return Err(
                "SDMFLOW_GLM_METRIC: 二元公式使用 TSS 或 AUCroc，计数与丰度使用 RMSE 或 Rsquared"
                    .into(),
            );
        }
        Ok(())
    }

    pub(crate) fn metric(&self, binary: bool) -> &str {
        match self.metric_eval.as_str() {
            "auto" if binary => "TSS",
            "auto" => "RMSE",
            "ROC" => "AUCroc",
            other => other,
        }
    }
}

/// ENMeval model selection inside each MAXENT training partition.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MaxentTuning {
    pub algorithm: String,
    pub fc: Vec<String>,
    pub rm: Vec<f64>,
    pub partitions: String,
    pub kfolds: usize,
    pub orientation: String,
    pub aggregation: Vec<usize>,
    pub group_column: Option<String>,
    pub metric_eval: String,
}

impl Default for MaxentTuning {
    fn default() -> Self {
        Self {
            algorithm: "maxnet".into(),
            fc: vec!["L".into()],
            rm: vec![0.5, 1.],
            partitions: "randomkfold".into(),
            kfolds: 10,
            orientation: "lat_lon".into(),
            aggregation: vec![2],
            group_column: None,
            metric_eval: "auc.val.avg".into(),
        }
    }
}

impl MaxentTuning {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.algorithm.as_str(), "maxnet" | "maxent.jar") {
            return Err("SDMFLOW_MAXENT_INNER_ALGORITHM: 内层使用 maxnet 或 maxent.jar".into());
        }
        if !matches!(
            self.metric_eval.as_str(),
            "auc.val.avg" | "auc.diff.avg" | "or.mtp.avg" | "or.10p.avg" | "AICc"
        ) {
            return Err(
                "SDMFLOW_MAXENT_INNER_METRIC: 请选择 ENMeval 的验证 AUC、AUC 差、遗漏率或 AICc"
                    .into(),
            );
        }
        if !(1..=16).contains(&self.fc.len().saturating_mul(self.rm.len())) {
            return Err(
                "SDMFLOW_MAXENT_INNER_GRID: 每个外折需 1 至 16 个特征与正则化倍数组合".into(),
            );
        }
        if self.fc.iter().enumerate().any(|(j, v)| {
            v.is_empty()
                || v.len() > 5
                || !"LQHPT".chars().filter(|&c| v.contains(c)).eq(v.chars())
                || self.fc[..j].contains(v)
        }) || self
            .rm
            .iter()
            .enumerate()
            .any(|(j, v)| !(0.001..=10000.).contains(v) || self.rm[..j].contains(v))
        {
            return Err("SDMFLOW_MAXENT_INNER_GRID: 特征按 LQHPT 排列，正则倍数在 0.001 至 10000 之间，候选不可重复".into());
        }
        if !matches!(
            self.partitions.as_str(),
            "randomkfold"
                | "jackknife"
                | "user"
                | "block"
                | "checkerboard"
                | "checkerboard1"
                | "checkerboard2"
                | "none"
        ) || self.partitions == "none" && self.metric_eval != "AICc"
            || !(2..=100).contains(&self.kfolds)
            || !matches!(
                self.orientation.as_str(),
                "lat_lon" | "lat_lat" | "lon_lon" | "lon_lat"
            )
        {
            return Err(
                "SDMFLOW_MAXENT_INNER_PARTITION: 请检查内层分区、方向或折数，none 仅允许 AICc"
                    .into(),
            );
        }
        let depth = self.aggregation.len();
        if !(1..=2).contains(&depth)
            || self.aggregation.contains(&0)
            || self.partitions == "checkerboard1" && depth != 1
            || self.partitions == "checkerboard2" && depth != 2
        {
            return Err(
                "SDMFLOW_MAXENT_INNER_AGGREGATION: 棋盘聚合因子应为一个或两个正整数".into(),
            );
        }
        if (self.partitions == "user") != self.group_column.is_some()
            || self.group_column.as_ref().is_some_and(|s| {
                s.trim().is_empty()
                    || s.len() > 256
                    || s.trim() != s
                    || s.chars().any(char::is_control)
            })
        {
            return Err(
                "SDMFLOW_MAXENT_INNER_GROUP: 仅 user 内层分区需指定独立组号列 group_column".into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Parameters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maxent_tuning: Option<MaxentTuning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glm_tuning: Option<GlmTuning>,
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
            maxent_tuning: None,
            glm_tuning: None,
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
        if let Some(rule) = &self.maxent_tuning {
            rule.validate()?;
        }
        if let Some(rule) = &self.glm_tuning {
            rule.validate()?;
        }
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
