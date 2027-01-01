mod convergence;
mod diagnostics;
pub use archive::restore;
pub(crate) fn archive_member_method(root: &Path) -> Result<String> {
    Ok(archive::json_file(&root.join("members.json"))?["method"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}
mod applicability;
mod climate;
pub use applicability::AoaOptions;
pub use climate::ClimateGroup;
mod archive;
mod background;
pub mod biomod;
mod blends;
pub mod enmeval;
mod ensemble_review;
mod execution;
mod figures;
mod group_diagnostics;
mod groups;
pub use group_diagnostics::GroupDiagnostics;
mod partitions;
mod portable;
mod prepare;
mod projection;
pub(super) use projection::grid as geography_grid;
pub use projection::{project_batch, projection_catalog, projection_response, PROJECTION_METRICS};
mod settings;
mod statistics;
pub use statistics::export_metric_guide;
mod environment;
mod screening;
mod thinning;
pub use environment::Axis as EnvironmentalBin;
mod training;
pub use portable::{export_portable, input_paths, recover_portable};
pub use prepare::{prepare, Preparation};
pub use training::{evaluate_folds, FoldEvaluation, Search};
mod spatial_cv;
mod splits;
mod table;
use super::{
    cells, checksum, fs, random, BTreeMap, BufWriter, File, Gray32Float, Grid, Layer, Path,
    PathBuf, Result, Summary, Tag, TiffEncoder, Write,
};
use sdmflow_engine::{
    ensemble,
    evaluation::{self, Range},
    model_trait::TrainingData,
    models::{Envelope, Fitted},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
pub use table::StackValueError;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EnsembleRule {
    pub metric: String,
    #[serde(default)]
    pub threshold: Option<f64>,
    pub method: String,
    pub mode: String,
}
impl EnsembleRule {
    pub fn validate(&self, response: &str) -> std::result::Result<(), String> {
        let allowed = sdmflow_engine::analysis::metrics(response)?;
        if self.metric != "user"
            && (self.metric == "MPA" || !allowed.iter().any(|item| item.key == self.metric))
        {
            return Err(format!(
                "SDMFLOW_UNKNOWN_METRIC: {response} 不支持 {} 筛选",
                self.metric
            ));
        }
        let method = self.method.as_str();
        let valid = match response {
            "multiclass" | "ordinal" => matches!(method, "EMmode" | "EMfreq"),
            "binary" | "presence" => matches!(method, "EMmean" | "EMmedian" | "EMca" | "EMwmean"),
            _ => matches!(method, "EMmean" | "EMmedian" | "EMwmean"),
        };
        if !valid {
            return Err(format!("SDMFLOW_RULE_METHOD: {response} 不支持 {method}"));
        }
        if !matches!(self.mode.as_str(), "absolute" | "reference")
            || self
                .threshold
                .is_some_and(|t| !t.is_finite() || self.metric == "BIAS" && t < 0.)
            || self.mode == "reference" && self.threshold.is_none_or(|t| t < 0.)
        {
            return Err(
                "SDMFLOW_RULE_THRESHOLD: 参考筛选须填非负阈值，BIAS 的容差须为非负数".into(),
            );
        }
        Ok(())
    }
}
fn score_map<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, f64>, D::Error> {
    struct Scores;
    impl<'de> serde::de::Visitor<'de> for Scores {
        type Value = BTreeMap<String, f64>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("成员编号与分数的对应表")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut m: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = m.next_entry::<String, f64>()? {
                if result.insert(key.clone(), value).is_some() {
                    return Err(serde::de::Error::custom(format!(
                        "SDMFLOW_DUPLICATE_SCORE: {key}"
                    )));
                }
            }
            Ok(result)
        }
    }
    d.deserialize_map(Scores)
}
fn scene_map<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, Vec<PathBuf>>, D::Error> {
    struct Scenes;
    impl<'de> serde::de::Visitor<'de> for Scenes {
        type Value = BTreeMap<String, Vec<PathBuf>>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("情景名和文件列表")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut m: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = m.next_entry::<String, Vec<PathBuf>>()? {
                if result.insert(key.clone(), value).is_some() {
                    return Err(serde::de::Error::custom(format!(
                        "SDMFLOW_DUPLICATE_SCENARIO: {key}"
                    )));
                }
            }
            Ok(result)
        }
    }
    d.deserialize_map(Scenes)
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    pub observations: PathBuf,
    pub evaluation: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enmeval: Option<enmeval::Options>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub biomod: Option<biomod::Options>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ensemble_na_rm: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub projection_on_0_1000: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection_digits: Option<u8>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub na_rm: bool,
    pub em_by: String,
    pub member_source: String,
    pub selection_metric: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ensemble_rules: Vec<EnsembleRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_diagnostics: Option<GroupDiagnostics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<sdmflow_engine::screen::Screen>,
    pub selection_dataset: String,
    pub score_threshold: Option<f64>,
    pub weight_decay: Option<f64>,
    pub chosen_members: Vec<String>,
    #[serde(default, deserialize_with = "score_map")]
    pub user_scores: BTreeMap<String, f64>,
    pub pa_column: usize,
    pub cv_column: usize,
    pub calibration_column: Option<String>,
    pub layers: Vec<PathBuf>,
    pub alignment: String,
    pub categorical: Vec<String>,
    pub formula: String,
    pub interactions: usize,
    pub curve_fixed: String,
    pub bivariate: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aoa: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub climate_groups: Vec<ClimateGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aoa_options: Option<AoaOptions>,
    pub curve_points: usize,
    pub surface_points: usize,
    pub odmap: BTreeMap<usize, String>,
    pub table_columns: Vec<String>,
    pub mask: Option<PathBuf>,
    pub template: Option<PathBuf>,
    #[serde(deserialize_with = "scene_map")]
    pub scenarios: BTreeMap<String, Vec<PathBuf>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub binary_metrics: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filter_metrics: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub range_pairs: Vec<[String; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projection_members: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[serde(deserialize_with = "scene_map")]
    pub prediction_stacks: BTreeMap<String, Vec<PathBuf>>,
    pub models: Vec<String>,
    pub tree: sdmflow_engine::trees::TreeOptions,
    pub response: String,
    pub cv: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cv_group: Option<String>,
    #[serde(skip_serializing_if = "spatial_cv::zero")]
    pub cv_block_km: f64,
    #[serde(skip_serializing_if = "spatial_cv::zero")]
    pub cv_buffer_km: f64,
    pub balance: String,
    pub folds: usize,
    pub seed: u64,
    pub workers: usize,
    pub background: usize,
    pub background_sizes: Vec<usize>,
    pub models_pa: BTreeMap<String, Vec<usize>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cv_series_length: Option<usize>,
    pub reference_sampling: bool,
    pub aggregation: usize,
    pub factor_priority: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub priority_masks: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bias_layer: Option<PathBuf>,
    pub pseudo_absence: String,
    pub min_km: f64,
    pub max_km: Option<f64>,
    pub sre_quantile: f64,
    pub ridge: f64,
    pub weights: String,
    pub prevalence: Option<f64>,
    pub scale_models: bool,
    pub reference_options: bool,
    pub dnn_recipe: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bigboss_options: bool,
    pub cutoff: f64,
    pub auto_threshold: bool,
    pub ensemble: String,
    pub min_auc: Option<f64>,
    pub alpha: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_filter: Vec<EnvironmentalBin>,
    #[serde(skip_serializing_if = "environment::is_first")]
    pub env_keep: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_seed: Option<u64>,
    pub thin_km: f64,
    pub deduplicate: bool,
    pub importance_reps: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub importance_variables: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub curve_variables: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diagnostic_models: Vec<String>,
    pub pa_repetitions: usize,
    pub cv_repetitions: usize,
    pub pa_seed: Option<u64>,
    pub training_fraction: f64,
    pub tune: bool,
    pub parameters: sdmflow_engine::options::Parameters,
    pub grid: BTreeMap<String, Vec<f64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub search: BTreeMap<String, Search>,
    pub tuning_metric: Option<String>,
}
impl Default for Project {
    fn default() -> Self {
        Self {
            observations: PathBuf::new(),
            evaluation: None,
            enmeval: None,
            biomod: None,
            ensemble_na_rm: false,
            projection_on_0_1000: false,
            projection_digits: None,
            na_rm: false,
            em_by: "PA+run".into(),
            member_source: "full".into(),
            selection_metric: None,
            ensemble_rules: vec![],
            group_diagnostics: None,
            screen: None,
            selection_dataset: "auto".into(),
            score_threshold: None,
            weight_decay: None,
            chosen_members: vec![],
            user_scores: BTreeMap::new(),
            pa_column: 1,
            cv_column: 1,
            calibration_column: None,
            layers: vec![],
            alignment: "strict".into(),
            categorical: vec![],
            formula: "simple".into(),
            interactions: 0,
            curve_fixed: "mean".into(),
            bivariate: false,
            aoa: false,
            climate_groups: Vec::new(),
            aoa_options: None,
            curve_points: 100,
            surface_points: 25,
            odmap: Default::default(),
            table_columns: vec![],
            mask: None,
            template: None,
            scenarios: BTreeMap::new(),
            binary_metrics: Default::default(),
            filter_metrics: Default::default(),
            range_pairs: Default::default(),
            projection_members: Default::default(),
            prediction_stacks: Default::default(),

            tree: Default::default(),
            models: vec!["GLM".into(), "SRE".into()],
            response: "presence".into(),
            cv: "kfold".into(),
            cv_group: None,
            cv_block_km: 0.,
            cv_buffer_km: 0.,
            balance: "presences".into(),
            folds: 5,
            seed: 42,
            workers: 1,
            background: 10000,
            background_sizes: vec![],
            models_pa: BTreeMap::new(),
            cv_series_length: None,
            reference_sampling: false,
            aggregation: 1,
            factor_priority: vec![],
            priority_masks: vec![],
            bias_layer: None,
            pseudo_absence: "random".into(),
            min_km: 0.,
            max_km: None,
            sre_quantile: 0.025,
            ridge: 1.,
            weights: "balanced".into(),
            prevalence: None,
            scale_models: false,
            reference_options: false,
            dnn_recipe: "inherit".into(),
            bigboss_options: false,
            cutoff: 0.5,
            auto_threshold: false,
            ensemble: "EMmean".into(),
            min_auc: None,
            alpha: 0.05,
            env_filter: Vec::new(),
            env_keep: "first".into(),
            env_seed: None,
            thin_km: 0.,
            deduplicate: false,
            importance_reps: 1,
            importance_variables: vec![],
            curve_variables: vec![],
            diagnostic_models: vec![],
            pa_repetitions: 1,
            cv_repetitions: 1,
            pa_seed: None,
            training_fraction: 0.8,
            tune: false,
            parameters: Default::default(),
            grid: Default::default(),
            search: Default::default(),
            tuning_metric: None,
        }
    }
}
impl Project {
    fn uses_bigboss(&self, algo: &str) -> bool {
        self.bigboss_options
            && matches!(
                algo,
                "CTA" | "GBM" | "GLM" | "MARS" | "RF" | "RFd" | "SRE" | "XGBOOST"
            )
    }
    pub fn options_for(&self, algo: &str) -> Self {
        let mut q = self.clone();
        let boss = self.uses_bigboss(algo);
        if (self.reference_options || boss) && q.binary() && q.weights == "balanced" {
            q.prevalence = Some(q.prevalence.unwrap_or(0.5));
        }
        if algo == "DNN" && self.dnn_recipe == "cito_matched" {
            let p = &mut q.parameters;
            q.tune = false;
            p.torch_cpu = true;
            p.dnn_layers = vec![16, 8];
            p.dnn_activation = "tanh".into();
            p.dnn_optimizer = "adam".into();
            p.dnn_sample_sd = true;
            p.dnn_auto_batch = false;
            p.batch = 32;
            p.epochs = Some(80);
            p.decay = 0.;
            p.learning_rate = 0.01;
        } else if algo == "DNN" && self.dnn_recipe != "inherit" {
            let p = &mut q.parameters;
            p.dnn_activation = if self.dnn_recipe == "tanh_sgd" {
                "tanh"
            } else {
                "selu"
            }
            .into();
            p.dnn_optimizer = if self.dnn_recipe == "selu_adam" {
                "adam"
            } else {
                "sgd"
            }
            .into();
            if matches!(self.dnn_recipe.as_str(), "cito_default" | "cito_lower") {
                q.tune = false;
                p.dnn_layers = vec![50, 50];
                p.torch_cpu = true;
                p.dnn_auto_batch = true;
                p.dnn_sample_sd = true;
                p.epochs = Some(100);
                p.learning_rate = if self.dnn_recipe == "cito_lower" {
                    0.001
                } else {
                    0.01
                };
                p.decay = 0.;
                p.regression_loss = "mse".into();
            }
        } else if self.reference_options || boss {
            if algo == "DNN" {
                q.parameters.dnn_activation = "tanh".into();
                q.parameters.dnn_optimizer = "adam".into();
                q.parameters.dnn_auto_batch = false;
                q.parameters.dnn_sample_sd = false;
            }
            match algo {
                "GLM" => {
                    q.formula = "quadratic".into();
                    q.interactions = 0;
                    q.ridge = 0.;
                }
                "DNN" if q.binary() => {
                    q.parameters.torch_cpu = true;
                    q.parameters.dnn_layers = vec![16, 8];
                    q.parameters.epochs = Some(80);
                    q.parameters.batch = 32;
                    q.parameters.decay = 0.;
                    q.parameters.learning_rate = 0.01;
                }
                "DNN" if !q.binary() => {
                    q.parameters.torch_cpu = true;
                    q.parameters.dnn_layers = vec![16, 8];
                    q.parameters.learning_rate = 0.01;
                    q.parameters.decay = 0.;
                    q.parameters.epochs = Some(if q.factor() { 12 } else { 30 });
                    q.parameters.batch = 32;
                    q.parameters.regression_loss = "mse".into();
                }
                "RF" | "RFd" => {
                    q.tree.rf_reference = true;
                    q.tree.rf_depth_limit = None;
                    q.tree.trees = 500;
                    q.tree.depth = 20;
                    q.tree.min_leaf = if q.binary() || q.factor() { 1 } else { 5 };
                    q.tree.mtry = Some(1);
                }
                "XGBOOST" => {
                    q.tree.xgb_histogram = q.binary();
                    q.tree.trees = 4;
                    q.tree.depth = 6;
                    q.tree.min_leaf = 1;
                    q.tree.shrinkage = 0.3;
                    q.tree.lambda = 1.;
                    q.tree.gamma = 0.;
                    q.tree.subsample = 1.;
                    q.tree.mtry = None;
                }
                "GBM" => {
                    q.tree.trees = 100;
                    q.tree.gbm_cv_folds = 0;
                    q.tree.gbm_depth = 1;
                    q.tree.gbm_min_leaf = 10;
                    q.tree.gbm_subsample = 0.5;
                    q.tree.gbm_shrinkage = 0.1;
                }
                "CTA" => {
                    q.tree.cta_depth = 30;
                    q.tree.cta_min_leaf = 7;
                    q.tree.cta_min_split = 20;
                    q.tree.cta_xval = 10;
                    q.tree.cta_cp = 0.01;
                }
                _ => {}
            }
            if boss {
                match algo {
                    "RF" | "RFd" => {
                        q.tree.mtry = Some(2.min((q.table_columns.len() + q.layers.len()).max(1)));
                        q.tree.min_leaf = 5;
                    }
                    "CTA" => {
                        q.tree.cta_depth = 10;
                        q.tree.cta_min_leaf = 5;
                        q.tree.cta_min_split = 5;
                        q.tree.cta_xval = 5;
                        q.tree.cta_cp = 0.001;
                    }
                    "GBM" => {
                        q.tree.trees = 2500;
                        q.tree.gbm_depth = 7;
                        q.tree.gbm_min_leaf = 5;
                        q.tree.gbm_shrinkage = 0.001;
                        q.tree.gbm_cv_folds = 3;
                    }
                    "XGBOOST" => {
                        q.tree.depth = 2;
                        q.tree.shrinkage = 1.;
                    }
                    "MARS" => q.parameters.mars_penalty = 2.,
                    "SRE" => q.sre_quantile = 0.025,
                    _ => {}
                }
            }
            if q.response == "ordinal" && matches!(algo, "GLM" | "GAM") {
                q.parameters.ordinal_method = "link".into();
            }
        }
        if algo != "MAXENT" {
            q.parameters.maxent_tuning = None;
        }
        if algo != "GLM" {
            q.parameters.glm_tuning = None
        } else if q.parameters.glm_tuning.is_some() {
            q.ridge = 0.;
            q.formula = self.formula.clone();
            q.interactions = self.interactions;
        }
        q
    }
    fn postfit(
        &self,
        algo: &str,
        model: Fitted,
        training: &TrainingData,
    ) -> std::result::Result<Fitted, String> {
        if self.scale_models && self.binary() && algo != "SRE" {
            model.calibrate(training)
        } else {
            Ok(model)
        }
    }
    fn wants_blends(&self) -> bool {
        // Preserve the existing full-refit grouping path for repeated jobs.
        let needs_group = self.group_diagnostics.is_some()
            && (self.em_by == "PA+run" || (self.pa_repetitions == 1 && self.cv_repetitions == 1));
        needs_group
            || !self.ensemble_rules.is_empty()
            || self.member_source != "full"
            || self.selection_dataset != "auto"
            || self.selection_metric.is_some()
            || self.score_threshold.is_some()
            || self.weight_decay.is_some()
            || !self.chosen_members.is_empty()
            || !self.user_scores.is_empty()
    }
    fn binary(&self) -> bool {
        matches!(self.response.as_str(), "binary" | "presence")
    }
    fn factor(&self) -> bool {
        matches!(self.response.as_str(), "multiclass" | "ordinal")
    }
    fn measure(&self, y: &[f64], pred: &[f64], k: usize) -> Result<serde_json::Value> {
        if self.binary() {
            return Ok(json!(evaluation::binary(y, pred, self.cutoff)?));
        }
        let raw = if self.factor() {
            let classes = |v: &[f64]| v.iter().map(|&x| x as usize).collect::<Vec<_>>();
            evaluation::classes(&classes(y), &classes(pred), k)?
        } else {
            evaluation::numeric(y, pred, self.layers.len() + self.table_columns.len())?
        };
        Ok(json!({"raw":raw}))
    }
    fn aggregate(&self, v: &[f64], weights: &[f64], cuts: &[f64]) -> Result<f64> {
        if self.factor() {
            return Ok(
                ensemble::vote(&v.iter().map(|&x| x as usize).collect::<Vec<_>>())?.0 as f64,
            );
        }
        Ok(ensemble::statistics(v, weights, cuts, None)?
            .pick(&self.ensemble)
            .ok_or("无法计算集成")?)
    }
    fn keys(&self) -> (&'static str, &'static str) {
        if self.binary() {
            ("AUCroc", "TSS")
        } else if self.factor() {
            ("Accuracy", "F1")
        } else {
            ("RMSE", "MAE")
        }
    }

    pub fn load(file: &Path) -> Result<Self> {
        Self::parse(file, false)
    }
    /// 只解析重组设置。实际验证在与原始训练工程和新投影层合并之后完成。
    pub fn load_assembly(file: &Path) -> Result<Self> {
        if file.metadata()?.len() > 1024 * 1024 {
            return Err("SDMFLOW_PROJECT_SIZE".into());
        }
        let mut p: Self = serde_json::from_slice(&fs::read(file)?)?;
        let abs = std::path::absolute(file)?;
        let parent = abs.parent().ok_or("SDMFLOW_PROJECT_PATH")?;
        for path in p
            .template
            .iter_mut()
            .chain(p.scenarios.values_mut().flatten())
        {
            if path.is_relative() {
                *path = parent.join(&*path);
            }
        }
        Ok(p)
    }
    pub fn load_for_preparation(file: &Path) -> Result<Self> {
        Self::parse(file, true)
    }
    fn parse(file: &Path, preparing: bool) -> Result<Self> {
        if file.metadata()?.len() > 1024 * 1024 {
            return Err("工程文件超过 1 MiB".into());
        }
        let mut p: Self = serde_json::from_slice(&fs::read(file)?)?;
        let absolute = std::path::absolute(file)?;
        let base = absolute.parent().ok_or("工程文件路径无效")?;
        if file
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("project.json"))
        {
            portable::check(base, &mut p)?;
            portable::nested(base, &mut p)?;
        }
        for path in input_paths(&mut p) {
            if path.is_relative() {
                *path = base.join(&*path)
            }
        }
        p.validate_for(preparing)?;
        Ok(p)
    }
    fn validate(&self) -> Result<()> {
        self.validate_for(false)
    }
    fn check_maxent_tuning(&self, preparing: bool) -> Result<()> {
        let Some(inner) = &self.parameters.maxent_tuning else {
            return Ok(());
        };
        if !self.models.iter().any(|m| m == "MAXENT") || !self.binary() {
            return Err(
                "SDMFLOW_MAXENT_INNER_REQUIRED: 折内调参需要二元或仅发生点响应并选中 MAXENT".into(),
            );
        }
        if self.tune || self.search.contains_key("MAXENT") || self.grid.contains_key("MAXENT") {
            return Err("SDMFLOW_MAXENT_INNER_CONFLICT: 不可与通用调参或 MAXENT 网格叠加".into());
        }
        if self.weights != "uniform" || self.prevalence.is_some() || self.screen.is_some() {
            return Err("SDMFLOW_MAXENT_INNER_WEIGHTS: 折内 MAXENT 使用等权固定变量，不能叠加流行率或自动筛选".into());
        }
        if self.bias_layer.is_some() && inner.metric_eval == "AICc" {
            return Err("SDMFLOW_MAXENT_INNER_AICC: 调查强度加权抽样不能作为等权背景似然域".into());
        }
        if inner.partitions.starts_with("checkerboard") && self.layers.is_empty() {
            return Err("SDMFLOW_MAXENT_INNER_GRID: 棋盘分区需要实际环境栅格".into());
        }
        if let Some(name) = &inner.group_column {
            let col = name.to_ascii_lowercase();
            let reserved = matches!(
                col.as_str(),
                "species"
                    | "scientificname"
                    | "物种"
                    | "response"
                    | "presence"
                    | "pa"
                    | "presence_absence"
                    | "occurrencestatus"
                    | "出现"
                    | "有无"
                    | "weight"
                    | "权重"
                    | "fold"
                    | "折号"
                    | "lon"
                    | "lat"
                    | "longitude"
                    | "latitude"
                    | "经度"
                    | "纬度"
                    | "decimallongitude"
                    | "decimallatitude"
            ) || col.starts_with("_pa")
                || col.starts_with("_alldata_run")
                || ["fold", "pa"].iter().any(|v| {
                    col.strip_prefix(v)
                        .is_some_and(|n| n.parse::<usize>().is_ok())
                });
            if reserved
                || self
                    .table_columns
                    .iter()
                    .chain(&self.calibration_column)
                    .any(|c| c.eq_ignore_ascii_case(name))
            {
                return Err("SDMFLOW_MAXENT_INNER_GROUP: 使用独立的内层验证组号列，不能复用响应、预测量或外折掩码".into());
            }
        }
        if !preparing && !crate::maxent_runner::installed() {
            return Err(
                "SDMFLOW_MAXENT_INNER_JAVA: 最终重拟合需要带 Maxent 3.4.4 的完整版镜像".into(),
            );
        }
        Ok(())
    }
    fn validate_for(&self, preparing: bool) -> Result<()> {
        if !(1..=execution::MAX_WORKERS).contains(&self.workers) {
            return Err("SDMFLOW_WORKERS: 并行训练任务数必须在 1 至 8 之间".into());
        }
        if !matches!(
            self.dnn_recipe.as_str(),
            "inherit"
                | "cito_matched"
                | "cito_default"
                | "cito_lower"
                | "selu_adam"
                | "selu_sgd"
                | "tanh_sgd"
        ) {
            return Err("SDMFLOW_DNN_RECIPE: 无效的 DNN 训练方式".into());
        }
        if self.reference_options && self.bigboss_options {
            return Err("SDMFLOW_OPTION_STRATEGY: 参考参数和 Bigboss 只能选一项".into());
        }
        projection::validate_options(self)?;
        applicability::validate(self)?;
        climate::validate(self)?;
        self.parameters.validate()?;
        self.check_maxent_tuning(preparing)?;
        if let Some(rule) = &self.parameters.glm_tuning {
            if !self.models.iter().any(|m| m == "GLM") {
                return Err("SDMFLOW_GLM_REQUIRED: 公式或逐步筛选需要选中 GLM".into());
            }
            if self.tune || self.search.contains_key("GLM") || self.grid.contains_key("GLM") {
                return Err(
                    "SDMFLOW_GLM_TUNING_CONFLICT: GLM 公式筛选与通用参数搜索不能同时使用".into(),
                );
            }
            rule.validate_for(&self.response, &self.formula)?;
        }
        if self.dnn_recipe == "cito_matched"
            && self.models.iter().any(|v| v == "DNN")
            && !self.binary()
        {
            return Err("SDMFLOW_DNN_RECIPE: cito 对照仅用于二元或出现点响应".into());
        }
        if self.parameters.maxnet_solver == "glmnet" && self.models.iter().any(|v| v == "MAXNET") {
            if self.weights != "uniform" || self.prevalence.is_some() {
                return Err(
                    "SDMFLOW_MAXNET_WEIGHTS: maxnet 参考路径仅支持等权样本，请关闭流行率加权"
                        .into(),
                );
            }
            if !self.categorical.is_empty() {
                return Err("SDMFLOW_MAXNET_CONTINUOUS: maxnet 参考路径仅支持连续环境变量".into());
            }
        }
        diagnostics::validate(self)?;
        group_diagnostics::validate(self)?;
        background::validate(self)?;
        spatial_cv::validate(self)?;
        environment::validate(self)?;
        if self
            .cv_series_length
            .is_some_and(|v| !(1..=50).contains(&v))
            || self.models_pa.iter().any(|(name, groups)| {
                self.response != "presence"
                    || !self.models.contains(name)
                    || groups.is_empty()
                    || groups.iter().any(|&g| g == 0 || g > self.pa_repetitions)
                    || groups.iter().collect::<HashSet<_>>().len() != groups.len()
            })
        {
            return Err("SDMFLOW_MODELS_PA: 请核对所选算法与背景组的编号".into());
        }
        if !preparing
            && !self.models_pa.is_empty()
            && (1..=self.pa_repetitions).any(|g| {
                !self.models.iter().any(|a| {
                    self.models_pa
                        .get(a)
                        .is_none_or(|groups| groups.contains(&g))
                })
            })
        {
            return Err("SDMFLOW_EMPTY_PA_MODELS: 至少一组背景没有安排训练模型".into());
        }
        if self
            .prevalence
            .is_some_and(|v| self.weights != "balanced" || !self.binary() || !(0. < v && v < 1.))
        {
            return Err(
                "SDMFLOW_PREVALENCE_RANGE: 目标出现比例仅用于二元平衡权重，须大于 0 且小于 1"
                    .into(),
            );
        }
        if self.scale_models && !self.binary() {
            return Err("SDMFLOW_SCALE_RESPONSE: 预测校准只适用于二元响应".into());
        }
        if self.cv.starts_with("biomod_")
            && ((!self.binary() && self.cv == "biomod_sample") || self.seed > i32::MAX as u64)
        {
            return Err("SDMFLOW_REFERENCE_SPLIT_OPTIONS: 向量抽样仅支持二元响应，参考分折的随机种子不能超过 2147483647".into());
        }
        if !preparing {
            let mut unique = HashSet::new();
            if self.ensemble_rules.len() > 16 {
                return Err("SDMFLOW_RULE_LIMIT: 最多 16 条集成规则".into());
            }
            for rule in &self.ensemble_rules {
                rule.validate(&self.response)?;
                if !unique.insert((&rule.metric, &rule.method)) {
                    return Err("SDMFLOW_RULE_DUPLICATE: 同一指标与集成方法只能设置一次".into());
                }
                if rule.metric == "user" && self.user_scores.is_empty() {
                    return Err("SDMFLOW_RULE_SCORES: 请填写成员评分".into());
                }
            }
            let metrics = sdmflow_engine::analysis::metrics(&self.response)?;
            for key in self
                .selection_metric
                .as_deref()
                .filter(|&v| v != "user")
                .into_iter()
                .chain(self.tuning_metric.as_deref().filter(|_| self.tune))
            {
                if key == "MPA" || !metrics.iter().any(|m| m.key == key) {
                    return Err(format!(
                        "SDMFLOW_UNKNOWN_METRIC: {} 无法使用 {key} 作为评分",
                        self.response
                    )
                    .into());
                }
            }
            if self.selection_metric.as_deref() == Some("BIAS")
                && self.score_threshold.is_some_and(|v| v < 0.)
            {
                return Err("SDMFLOW_BIAS_TOLERANCE: 允许偏离 1 的距离必须大于或等于零".into());
            }
        }
        if !matches!(self.member_source.as_str(), "full" | "folds" | "both")
            || !matches!(
                self.selection_dataset.as_str(),
                "auto" | "biomod" | "calibration" | "validation" | "evaluation"
            )
            || self.weight_decay.is_some_and(|v| !v.is_finite() || v <= 0.)
            || self.score_threshold.is_some_and(|v| !v.is_finite())
            || self.selection_dataset == "evaluation" && self.evaluation.is_none()
            || self.user_scores.values().any(|v| !v.is_finite())
            || self.chosen_members.len() != self.chosen_members.iter().collect::<HashSet<_>>().len()
        {
            return Err("SDMFLOW_SELECTION_OPTIONS".into());
        }
        if !matches!(self.alignment.as_str(), "strict" | "nearest" | "bilinear") {
            return Err("栅格对齐方式错误".into());
        }
        training::validate_search(self)?;
        if self.grid.iter().any(|(key, v)| {
            !self.models.contains(key)
                || v.is_empty()
                || v.len() > 64
                || v.iter().any(|x| !x.is_finite() || *x < 0.)
        }) {
            return Err("SDMFLOW_TUNING_GRID".into());
        }
        if self.layers.is_empty() == self.table_columns.is_empty()
            || self.table_columns.len() > 24
            || !self.table_columns.is_empty() && (self.mask.is_some() || self.template.is_some())
            || self.table_columns.iter().enumerate().any(|(i, v)| {
                v.is_empty()
                    || v.starts_with(['=', '+', '-', '@'])
                    || self.table_columns[..i].contains(v)
            })
            || self.layers.len() > 24
            || (!preparing && self.models.is_empty())
            || self.seed == 0
            || !(2..=30).contains(&self.folds)
            || !(0. ..0.5).contains(&self.sre_quantile)
            || !(0. ..=1.).contains(&self.cutoff)
            || !(0. < self.alpha && self.alpha < 1.)
            || self.min_auc.is_some_and(|x| !(0. ..=1.).contains(&x))
            || !self.ridge.is_finite()
            || self.ridge < 0.
            || !(0. ..=20040.).contains(&self.thin_km)
            || !(0. ..=20040.).contains(&self.min_km)
            || self
                .max_km
                .is_some_and(|x| !(self.min_km..=20040.).contains(&x))
            || !matches!(
                self.formula.as_str(),
                "simple" | "quadratic" | "polynomial" | "s_smoother"
            )
            || self.interactions > 2
            || !matches!(self.curve_fixed.as_str(), "mean" | "median" | "min" | "max")
            || (!self.categorical.is_empty() && self.models.iter().any(|name| name == "MAXENT"))
            || self.importance_reps > 100
            || !(1..=50).contains(&self.pa_repetitions)
            || !(1..=50).contains(&self.cv_repetitions)
            || !matches!(self.balance.as_str(), "presences" | "absence" | "all")
            || self.pa_seed == Some(0)
            || !matches!(
                self.em_by.as_str(),
                "all" | "PA" | "algo" | "PA+algo" | "PA+run"
            )
            || !(1..=50).contains(&self.pa_column)
            || !(1..=50).contains(&self.cv_column)
            || !(0. < self.training_fraction && self.training_fraction < 1.)
            || (self.pa_repetitions > 1 && self.response != "presence")
            || (self.cv_repetitions > 1
                && !matches!(
                    self.cv.as_str(),
                    "random"
                        | "kfold"
                        | "group"
                        | "grid"
                        | "biomod_kfold"
                        | "biomod_random"
                        | "biomod_sample"
                        | "user"
                        | "calibration"
                        | "env_all"
                        | "strat_both"
                ))
            || self.pa_repetitions * self.cv_repetitions > 100
            || self.background > 100000
            || self.scenarios.len() > 64
            || !matches!(self.weights.as_str(), "balanced" | "uniform" | "user")
            || !matches!(
                self.ensemble.as_str(),
                "EMmean" | "EMmedian" | "EMwmean" | "EMca" | "EMmode" | "EMfreq"
            )
            || !matches!(
                self.response.as_str(),
                "presence"
                    | "binary"
                    | "count"
                    | "relative"
                    | "abundance"
                    | "multiclass"
                    | "ordinal"
            )
            || (!self.binary()
                && (self.min_auc.is_some()
                    || self.pseudo_absence != "random"
                    || self.ensemble == "EMca"
                    || self.weights == "balanced"))
            || (self.factor() && !matches!(self.ensemble.as_str(), "EMmode" | "EMfreq"))
            || (!self.factor() && matches!(self.ensemble.as_str(), "EMmode" | "EMfreq"))
            || !matches!(
                self.pseudo_absence.as_str(),
                "random" | "disk" | "sre" | "user"
            )
            || (self.response == "presence"
                && self.pseudo_absence != "user"
                && (self.background == 0
                    || matches!(self.cv.as_str(), "user" | "calibration")
                    || self.weights == "user"))
            || (self.response == "binary" && self.pseudo_absence != "random")
        {
            return Err("SDMFLOW_BAD_PROJECT: 变量、折数、阈值、背景点或权重设置无效".into());
        }
        let mut names = HashSet::new();
        for n in &self.models {
            let allowed = if self.binary() {
                true
            } else if self.factor() {
                matches!(
                    n.as_str(),
                    "CTA" | "DNN" | "FDA" | "MARS" | "RF" | "XGBOOST"
                ) || (self.response == "ordinal" && matches!(n.as_str(), "GLM" | "GAM"))
            } else {
                matches!(
                    n.as_str(),
                    "CTA" | "DNN" | "GAM" | "GBM" | "GLM" | "MARS" | "RF" | "XGBOOST"
                )
            };
            if !allowed {
                return Err(format!("模型 {n} 不适用于响应类型 {}", self.response).into());
            }
            if !matches!(
                n.as_str(),
                "GLM"
                    | "SRE"
                    | "CTA"
                    | "RF"
                    | "RFd"
                    | "GBM"
                    | "XGBOOST"
                    | "GAM"
                    | "FDA"
                    | "MARS"
                    | "ANN"
                    | "DNN"
                    | "MAXNET"
                    | "MAXENT"
            ) || !names.insert(n)
            {
                return Err(format!("算法未支持或重复 {n}").into());
            }
        }
        let mut seen = HashSet::new();
        for k in self.scenarios.keys() {
            validate_scenario_name(k)?;
            if !seen.insert(k.to_uppercase()) {
                return Err("SDMFLOW_SCENARIO_NAME: 情景名重复".into());
            }
        }
        Ok(())
    }
}
pub fn validate_scenario_name(name: &str) -> std::result::Result<(), String> {
    let key = name.to_uppercase();
    let device = ["COM", "LPT"].iter().any(|prefix| {
        key.strip_prefix(prefix).is_some_and(|rest| {
            matches!(
                rest,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if name.is_empty()
        || name.len() > 96
        || !name
            .chars()
            .all(|v| v.is_alphanumeric() || v == '-' || v == '_')
        || matches!(
            key.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "CURRENT"
                | "UNCERTAINTY"
                | "PROJECTION"
                | "FOLDS"
                | "ENSEMBLES"
                | "MAXENT"
                | "THIRDPARTY"
        )
        || device
    {
        Err(format!(
            "SDMFLOW_SCENARIO_NAME: {name} 是保留名称或格式不合法，请更换目录名"
        ))
    } else {
        Ok(())
    }
}

struct Data {
    names: Vec<String>,
    grid: Grid,
    layers: Vec<Layer>,
}
impl Data {
    fn open(paths: &[PathBuf], p: &Project) -> Result<Self> {
        Self::read_layers(paths, p, 24)
    }
    fn read_layers(paths: &[PathBuf], p: &Project, limit: usize) -> Result<Self> {
        let names = paths
            .iter()
            .map(|p| {
                p.file_stem()
                    .and_then(|x| x.to_str())
                    .unwrap_or("")
                    .to_string()
            })
            .collect::<Vec<_>>();
        if names.is_empty()
            || names.len() > limit
            || names.iter().enumerate().any(|(i, n)| {
                n.is_empty()
                    || n.starts_with(['=', '+', '-', '@'])
                    || names[..i].iter().any(|k| k.eq_ignore_ascii_case(n))
            })
        {
            return Err("图层数量或文件名不符合要求".into());
        }
        let mut layers = paths
            .iter()
            .map(|p| Layer::open(p).map_err(|e| format!("{} — {e}", p.display()).into()))
            .collect::<Result<Vec<_>>>()?;
        let grid = if let Some(template) = &p.template {
            let layer = Layer::open(template)?;
            if layer.projection.is_some() {
                return Err("SDMFLOW_TEMPLATE_CRS: 模板必须为 EPSG:4326 经纬度栅格".into());
            }
            layer.grid
        } else {
            layers[0].grid.clone()
        };
        for (layer, name) in layers.iter_mut().zip(&names) {
            layer.align(&grid, &p.alignment, p.categorical.contains(name))?
        }
        if layers
            .iter()
            .map(|l| {
                l.grid.width as u64 * l.chunk.1.min(l.grid.height) as u64 * 8
                    + if l.target.is_some() {
                        8 * grid.width as u64
                    } else {
                        0
                    }
            })
            .sum::<u64>()
            > 192 * 1024 * 1024
        {
            return Err("SDMFLOW_MEMORY_LIMIT".into());
        }
        Ok(Self {
            names,
            grid,
            layers,
        })
    }
}

pub(super) fn geography_layers(p: &Project) -> Result<(Grid, Vec<String>, Vec<Layer>)> {
    let d = Data::open(&p.layers, p)?;
    Ok((d.grid, d.names, d.layers))
}

#[derive(Clone)]
struct Record {
    id: u32,
    source: Option<usize>,
    x: Vec<f64>,
    y: f64,
    weight: f64,
    fold: usize,
    lon: f64,
    lat: f64,
}
fn centre(g: &Grid, id: u32) -> (f64, f64) {
    (
        crate::longitude(g.x + ((id % g.width) as f64 + 0.5) * g.dx),
        g.y - ((id / g.width) as f64 + 0.5) * g.dy,
    )
}
fn great_circle(lon: f64, lat: f64, b: &Record) -> f64 {
    let h = ((lat - b.lat).to_radians() / 2.).sin().powi(2)
        + lat.to_radians().cos()
            * b.lat.to_radians().cos()
            * ((lon - b.lon).to_radians() / 2.).sin().powi(2);
    12742.0176 * h.clamp(0., 1.).sqrt().asin()
}
fn input(
    p: &Project,
    grid: Option<&Grid>,
    progress: &Progress,
    dropped: &mut Vec<(usize, &'static str)>,
) -> Result<BTreeMap<u32, Record>> {
    if fs::metadata(&p.observations)?.len() > 64 * 1024 * 1024 {
        return Err("记录表超过 64 MiB".into());
    }
    let mut table = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(&p.observations)?;
    let headers = table.headers()?.clone();
    let column = |keys: &[&str]| -> Result<Option<usize>> {
        let matches = headers
            .iter()
            .enumerate()
            .filter(|(_, name)| keys.iter().any(|k| k.eq_ignore_ascii_case(name)))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if matches.len() > 1 {
            return Err(format!("重复列 {}", keys[0]).into());
        }
        Ok(matches.first().copied())
    };
    let cx = column(&["longitude", "lon", "decimallongitude", "经度"])?;
    let cy = column(&["latitude", "lat", "decimallatitude", "纬度"])?;
    if cx.is_some() != cy.is_some()
        || cx.is_none()
            && (grid.is_some()
                || p.thin_km > 0.
                || p.pseudo_absence == "disk"
                || p.cv_buffer_km > 0.
                || matches!(p.cv.as_str(), "strat_x" | "strat_y" | "block" | "grid")
                || p.models.iter().any(|s| s == "MAXENT"))
    {
        return Err("当前计算需要完整的经纬度列".into());
    }
    let predictors = table::columns(&p.table_columns, &headers)?;
    let sp = column(&["species", "scientificname", "物种"])?;
    let taxon = enmeval::input_options(p).and_then(|o| o.taxon.as_deref());
    if sp.is_none() && taxon.is_none() {
        return Err("SDMFLOW_SPECIES_MISSING: 缺少 species".into());
    }
    let resp = column(&[
        "response",
        "presence",
        "pa",
        "presence_absence",
        "occurrencestatus",
        "出现",
        "有无",
    ])?;
    let field = format!("fold{}", p.cv_column);
    let calibration = if p.cv == "calibration" {
        let key = p
            .calibration_column
            .as_deref()
            .ok_or("SDMFLOW_RUN_MISSING")?;
        Some(column(&[key])?.ok_or_else(|| format!("SDMFLOW_RUN_MISSING: {key}"))?)
    } else {
        None
    };
    let fold = column(&[&field])?.or(if p.cv_column == 1 {
        column(&["fold", "折号"])?
    } else {
        None
    });
    let pa = if p.pseudo_absence == "user" {
        let key = format!("pa{}", p.pa_column);
        Some(column(&[&key])?.ok_or_else(|| format!("缺少 {key} 掩码列"))?)
    } else {
        None
    };
    let weight = column(&["weight", "权重"])?;
    let mut seen = BTreeMap::<u32, Record>::new();
    let mut sites = std::collections::HashMap::new();
    let mut species = String::new();
    let enm = enmeval::input_options(p);
    let mut occurrences = HashSet::new();
    for (idx, r) in table.records().enumerate() {
        if idx % 512 == 0 {
            progress.check()?;
        }
        let r = r?;
        let line = idx + 2;
        if idx >= 150000 {
            return Err("记录过多，单次最多 150000 行".into());
        }
        let label = sp
            .map(|i| &r[i])
            .or(taxon)
            .ok_or("SDMFLOW_SPECIES_MISSING")?;
        if label.is_empty()
            || !species.is_empty() && species != label
            || taxon.is_some_and(|v| v != label)
        {
            return Err(format!("SDMFLOW_SPECIES_MISMATCH: 第 {line} 行物种名缺失或不一致").into());
        }
        if species.is_empty() {
            species = label.into()
        }
        let y = if !p.binary() {
            let v = r[resp.ok_or("缺少 response 列")?].parse::<f64>()?;
            if !v.is_finite()
                || v < 0.
                || match p.response.as_str() {
                    "count" => v.fract() != 0.,
                    "relative" => v > 1.,
                    "multiclass" | "ordinal" => v.fract() != 0. || v >= 64.,
                    _ => false,
                }
            {
                return Err(format!("第 {line} 行响应值不符合数据类型").into());
            }
            v
        } else {
            match resp.map(|i| r[i].to_ascii_lowercase()).as_deref() {
                Some("na" | "" | "0" | "0.0" | "false") if pa.is_some() => 0.,
                Some("na" | "")
                    if (grid.is_none() || p.reference_sampling) && p.response == "presence" =>
                {
                    0.
                }
                None | Some("na" | "") if p.cv == "enm_background" => 0.,
                None if p.cv == "enm_testing"
                    || enm.is_some_and(|o| o.background_file.is_some()) =>
                {
                    1.
                }
                None if p.response == "presence" && pa.is_none() => 1.,
                Some("true" | "1" | "1.0" | "present" | "presence" | "有" | "出现") => 1.,
                Some("false" | "0" | "0.0" | "absent" | "absence" | "无")
                    if p.response == "binary" =>
                {
                    0.
                }
                _ => return Err(format!("第 {line} 行响应值与所选数据类型不一致").into()),
            }
        };
        if let Some(j) = pa {
            match r[j].to_ascii_lowercase().as_str() {
                "1" | "true" => {}
                "0" | "false" if y == 0. => {
                    dropped.push((line, "unselected"));
                    continue;
                }
                _ => return Err(format!("第 {line} 行的伪缺失掩码无效或排除了出现点").into()),
            }
        }
        let fold = if let Some(j) = calibration {
            match r[j].to_ascii_lowercase().as_str() {
                "true" | "1" => 0,
                "false" | "0" => 1,
                "na" | "" => spatial_cv::MASKED,
                _ => {
                    return Err(
                        format!("第 {line} 行需要 TRUE、FALSE、1、0 或 NA 作为训练掩码").into(),
                    )
                }
            }
        } else if p.cv == "user"
            || (matches!(p.cv.as_str(), "enm" | "enm_background" | "enm_testing")
                && enm.is_some_and(|o| o.partitions == "user"))
        {
            r[fold.ok_or("缺少 fold 列")?].parse::<usize>()?
        } else {
            0
        };
        let weight = if p.weights == "user" {
            r[weight.ok_or("缺少 weight 列")?].parse::<f64>()?
        } else {
            1.
        };
        if !weight.is_finite() || weight <= 0. || p.cv == "user" && !(1..=30).contains(&fold) {
            return Err(format!("第 {line} 行权重或折号无效").into());
        }
        let lon = cx
            .map(|i| r[i].parse::<f64>())
            .transpose()?
            .unwrap_or(f64::NAN);
        let lat = cy
            .map(|i| r[i].parse::<f64>())
            .transpose()?
            .unwrap_or(f64::NAN);
        if cx.is_some()
            && (!grid.map_or_else(
                || (-180. ..=180.).contains(&lon),
                |g| g.accepts_longitude(lon),
            ) || !(-90. ..=90.).contains(&lat))
        {
            return Err(format!("第 {line} 行经纬度无效").into());
        }
        let lon = crate::longitude(lon);
        let id = if let Some(g) = grid {
            let col = g.column(lon).floor();
            let row = ((g.y - lat) / g.dy).floor();
            if !(col >= 0. && col < g.width as f64 && row >= 0. && row < g.height as f64) {
                return Err(format!("第 {line} 行不在栅格内").into());
            }
            row as u32 * g.width + col as u32
        } else {
            idx as u32
        };
        let Some(x) = table::complete(&r, &predictors, enm.map_or(p.na_rm, |o| o.na_rm))? else {
            dropped.push((line, "missing_environment"));
            continue;
        };
        // A background row can share a cell with an occurrence; it is not an absence.
        if grid.is_some()
            && y == 1.
            && enm.is_some_and(|o| o.remove_duplicates)
            && !occurrences.insert(id)
        {
            dropped.push((line, "duplicate"));
            continue;
        }
        if enm.is_none() && p.deduplicate && grid.is_none() && lon.is_finite() && lat.is_finite() {
            let bits = |v: f64| if v == 0. { 0 } else { v.to_bits() };
            let key = (bits(if lon == 180. { -180. } else { lon }), bits(lat));
            if let Some(&first) = sites.get(&key) {
                let prior = &seen[&first];
                if prior.y != y || prior.fold != fold || prior.weight != weight || prior.x != x {
                    return Err(format!("SDMFLOW_DUPLICATE_SITE: 第 {line} 行与同一位置的记录在标签、分折、权重或环境值上冲突").into());
                }
                dropped.push((line, "duplicate"));
                continue;
            }
            sites.insert(key, id);
        }
        let key = if enm.is_some() { idx as u32 } else { id };
        if let Some(old) = seen.get(&key) {
            if !p.deduplicate || old.y != y || old.fold != fold || old.weight != weight {
                return Err(format!("第 {line} 行与已有记录同像元或标签冲突").into());
            }
            dropped.push((line, "duplicate"));
            continue;
        }
        seen.insert(
            key,
            Record {
                id,
                source: Some(line),
                x,
                y,
                weight,
                fold,
                lon,
                lat,
            },
        );
    }
    if seen.is_empty() {
        return Err("缺少出现记录".into());
    }
    Ok(seen)
}
fn sample(
    p: &Project,
    data: &mut Data,
    dropped: &mut Vec<(usize, &'static str)>,
    progress: &Progress,
    reserved: &HashSet<u32>,
    env_audit: &mut environment::Audit,
) -> Result<Vec<Record>> {
    let g = &data.grid;
    let mut input = input(p, Some(g), progress, dropped)?;
    let enm = enmeval::input_options(p);
    if input
        .values()
        .any(|r| (enm.is_none() || r.y == 1.) && reserved.contains(&r.id))
    {
        return Err("SDMFLOW_EVALUATION_OVERLAP: 训练与独立评估存在相同像元".into());
    }
    let mut mask = if let Some(path) = &p.mask {
        let mut m = Layer::open(path)?;
        m.align(g, &p.alignment, true)?;
        Some(m)
    } else {
        None
    };
    let mut omitted = HashSet::new();
    for (i, (key, r)) in input.iter_mut().enumerate() {
        if i % 256 == 0 {
            progress.check()?;
        }
        let (col, row) = ((r.id % g.width) as usize, r.id / g.width);
        if let Some(m) = mask.as_mut() {
            if !(m.row(row)?[col] > 0.) {
                return Err(format!("第 {} 行不在掩膜内", r.source.unwrap_or(0)).into());
            }
        }
        for layer in &mut data.layers {
            let v = layer.row(row)?[col];
            if !v.is_finite() {
                if enm.map_or(p.na_rm, |o| o.na_rm) {
                    dropped.push((r.source.unwrap_or(0), "missing_environment"));
                    omitted.insert(*key);
                    break;
                }
                return Err(format!("第 {} 行位于 NoData 像元", r.source.unwrap_or(0)).into());
            }
            r.x.push(v);
        }
    }
    input.retain(|key, _| !omitted.contains(key));
    let mut rows = thinning::filter(input.values().cloned(), p.thin_km, dropped, progress)?;
    *env_audit = environment::raster(
        p,
        &data.names,
        g,
        &mut data.layers,
        &mut mask,
        &mut rows,
        dropped,
        progress,
    )?;
    if enmeval::automatic::use_memory(p, g) {
        enmeval::automatic::draw(p, data, mask, &mut rows, progress)?;
        return Ok(rows);
    }
    if p.response == "presence" && p.pseudo_absence != "user" {
        // ENMeval draws background independently of the withheld occurrences.
        // A presence is not a negative observation; it can also be sampled as background.
        let no_reserved = HashSet::new();
        let reserved = if enm.is_some() {
            &no_reserved
        } else {
            reserved
        };
        let occupied = if enm.is_some() && p.pseudo_absence == "random" {
            HashSet::new()
        } else {
            input.values().map(|r| r.id).collect::<HashSet<_>>()
        };
        if p.bias_layer.is_some() {
            let unavailable = occupied
                .iter()
                .copied()
                .chain(reserved.iter().copied())
                .collect();
            return background::biased(p, data, rows, mask, &unavailable, progress);
        }
        if p.reference_sampling {
            if rows.iter().any(|r| r.y == 0.) {
                if p.aggregation > 1 {
                    return Err("SDMFLOW_PA_CANDIDATE_AGGREGATION".into());
                }
                if !p.priority_masks.is_empty() {
                    return Err(
                        "SDMFLOW_PA_PRIORITY_CANDIDATES: 已有候选点时请使用 CSV 优先列".into(),
                    );
                }
                return background::points(p, &data.names, rows, progress);
            }
            let unavailable = occupied
                .iter()
                .copied()
                .chain(reserved.iter().copied())
                .collect();
            background::raster(p, data, &mut rows, mask, &unavailable, dropped, progress)?;
            return Ok(rows);
        }
        let mut seed = p.pa_seed.unwrap_or(p.seed);
        let mut num = 0u64;
        let mut selected = vec![];
        let envelope = if p.pseudo_absence == "sre" {
            Some(Envelope::new(
                &rows.iter().map(|r| r.x.as_slice()).collect::<Vec<_>>(),
                p.sre_quantile,
            )?)
        } else {
            None
        };
        cells(&mut data.layers, g, |id, x| {
            if id % g.width == 0 {
                progress.check()?;
            }
            if reserved.contains(&id) || occupied.contains(&id) || x.iter().any(|v| !v.is_finite())
            {
                return Ok(());
            }
            if let Some(m) = mask.as_mut() {
                if !(m.row(id / g.width)?[(id % g.width) as usize] > 0.) {
                    return Ok(());
                }
            }
            let (lon, lat) = centre(g, id);
            if let Some(e) = &envelope {
                if e.predict(x) > 0. {
                    return Ok(());
                }
            }
            if p.pseudo_absence == "disk" {
                let mut nearest = f64::INFINITY;
                for (i, r) in rows.iter().enumerate() {
                    if i % 512 == 0 {
                        progress.check()?;
                    }
                    nearest = nearest.min(great_circle(lon, lat, r));
                    if nearest < p.min_km {
                        return Ok(());
                    }
                }
                if p.max_km.is_some_and(|max| nearest > max) {
                    return Ok(());
                }
            }
            num += 1;
            let j = if selected.len() < p.background {
                selected.len()
            } else {
                (random(&mut seed) % num) as usize
            };
            if j < p.background {
                let record = Record {
                    id,
                    source: None,
                    x: x.to_vec(),
                    y: 0.,
                    weight: 1.,
                    fold: 0,
                    lon,
                    lat,
                };
                if selected.len() == j {
                    selected.push(record)
                } else {
                    selected[j] = record
                }
            }
            Ok(())
        })?;
        rows.extend(selected);
    }
    rows.sort_by_key(|r| r.source.unwrap_or(usize::MAX));
    Ok(rows)
}

fn folds(p: &Project, names: &[String], rows: &mut [Record]) -> Result<usize> {
    let (k, _) = spatial_cv::split(p, names, rows)?;
    validation_check(p, rows, k)?;
    Ok(k)
}
fn assign_folds(p: &Project, names: &[String], rows: &mut [Record]) -> Result<usize> {
    let stratified = p.binary() || p.factor();
    let groups = if stratified {
        1 + rows.iter().map(|r| r.y as usize).max().unwrap_or(0)
    } else {
        1
    };
    if stratified && !(2..=64).contains(&groups) {
        return Err("响应列至少需要两个类别".into());
    }
    let mut seed = p.seed;
    if p.cv == "calibration" {
        return Ok(1);
    }
    if let Some(method) = p.cv.strip_prefix("biomod_") {
        let levels = if method == "random" && p.response != "presence" {
            background::sampling_levels(p, names, rows)?
        } else {
            vec![]
        };
        if !p.binary() || !levels.is_empty() {
            let y = rows.iter().map(|r| r.y).collect::<Vec<_>>();
            let split = sdmflow_engine::sampling::response_folds(
                &y,
                &p.response,
                &levels,
                method,
                p.folds,
                p.training_fraction,
                p.seed,
                p.cv_column,
            )?;
            for (r, f) in rows.iter_mut().zip(split) {
                r.fold = f;
            }
            return Ok(if method == "kfold" { p.folds } else { 1 });
        }
        if rows.iter().any(|r| r.y != 0. && r.y != 1.) {
            return Err("SDMFLOW_INVALID_BINARY".into());
        }
        let y = rows.iter().map(|r| r.y as u8).collect::<Vec<_>>();
        let history = background::previous_sizes(p);
        let split = sdmflow_engine::sampling::binary_folds_after(
            &y,
            method,
            p.folds,
            p.training_fraction,
            p.seed,
            p.cv_column,
            &history,
        )
        .map_err(|code| format!("{code}: 当前比例或折数不能保证每个训练集和验证集均有两类样本"))?;
        for (r, f) in rows.iter_mut().zip(split) {
            r.fold = f
        }
        return Ok(if method == "kfold" { p.folds } else { 1 });
    }
    if p.cv == "random" {
        for group in 0..groups {
            let mut ix = rows
                .iter()
                .enumerate()
                .filter_map(|(i, r)| (!stratified || r.y == group as f64).then_some(i))
                .collect::<Vec<_>>();
            if ix.len() < 2 {
                return Err("随机留出需要每类至少两个记录".into());
            }
            for i in (1..ix.len()).rev() {
                ix.swap(i, random(&mut seed) as usize % (i + 1))
            }
            let n_keep =
                ((ix.len() as f64 * p.training_fraction).round() as usize).clamp(1, ix.len() - 1);
            for (i, id) in ix.into_iter().enumerate() {
                rows[id].fold = usize::from(i >= n_keep);
            }
        }
        return Ok(1);
    }
    let k = match p.cv.as_str() {
        "user" => rows.iter().map(|r| r.fold).max().unwrap_or(0),
        "block" => 4,
        "kfold" | "strat_x" | "strat_y" => p.folds,
        s if s.starts_with("env:") => p.folds,
        _ => return Err("交叉验证策略无效".into()),
    };
    if !(2..=30).contains(&k) {
        return Err("需要 2 至 30 折".into());
    }
    if p.cv == "block" {
        let cut = partitions::threshold(rows, p.factor())?;
        partitions::block(rows, cut)?;
    } else if p.cv == "kfold" {
        for y in 0..groups {
            let mut indices = rows
                .iter()
                .enumerate()
                .filter_map(|(i, r)| (!stratified || r.y == y as f64).then_some(i))
                .collect::<Vec<_>>();
            for i in (1..indices.len()).rev() {
                let j = random(&mut seed) as usize % (i + 1);
                indices.swap(i, j)
            }
            for (i, j) in indices.into_iter().enumerate() {
                rows[j].fold = i % k + 1;
            }
        }
    } else if p.cv != "user" {
        let col = if let Some(index) = p.cv.strip_prefix("env:") {
            let n = index.parse::<usize>()?;
            if n == 0 || n > p.layers.len() + p.table_columns.len() {
                return Err("环境变量序号无效".into());
            }
            Some(n - 1)
        } else {
            None
        };
        let longitude = partitions::axis(rows);
        let value = |r: &Record| match col {
            Some(j) => r.x[j],
            None if p.cv == "strat_y" => r.lat,
            None => longitude(r.lon),
        };
        let balance = if p.balance == "all" {
            None
        } else {
            Some((
                partitions::threshold(rows, p.factor())?,
                p.balance == "presences",
            ))
        };
        partitions::strata(rows, k, value, balance, col.is_some())?;
    }
    Ok(k)
}

fn validation_check(p: &Project, rows: &[Record], k: usize) -> Result<()> {
    validate_roles(p, rows, k).map_err(|err| {
        if p.cv_buffer_km > 0. && !spatial_cv::per_fold(p) {
            return format!("SDMFLOW_CV_BUFFER_EMPTY: {err}。缓冲排除行不进入训练、验证或本次全量拟合，请检查距离与样本构成").into();
        }
        err
    })
}

fn validate_roles(p: &Project, rows: &[Record], k: usize) -> Result<()> {
    let stratified = p.binary() || p.factor();
    let groups = if p.binary() {
        2
    } else if p.factor() {
        1 + rows.iter().map(|r| r.y as usize).max().unwrap_or(0)
    } else {
        1
    };
    if stratified && !(2..=64).contains(&groups) {
        return Err("响应列至少需要两个类别".into());
    }
    if p.cv == "calibration" {
        return splits::check_mask(rows, groups, stratified, p.binary()).map(|_| ());
    }
    for fold in 1..=k {
        for label in 0..groups {
            let group = |r: &&Record| !stratified || r.y == label as f64;
            if !rows.iter().filter(group).any(|r| r.fold != fold)
                || !rows
                    .iter()
                    .any(|r| r.fold == fold && (!p.binary() || r.y == label as f64))
            {
                return Err(format!("第 {fold} 折为空或缺少必要类别，请核查折表").into());
            }
        }
    }
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct Bundle {
    version: usize,
    #[serde(default)]
    classes: usize,
    variables: Vec<String>,
    names: Vec<String>,
    fits: Vec<Fitted>,
    weights: Vec<f64>,
    ranges: Vec<(f64, f64)>,
    selected: Vec<usize>,
    #[serde(default)]
    cutoffs: Vec<f64>,
    #[serde(default)]
    reference: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comparison: Option<Comparison>,
}
#[derive(Serialize, Deserialize)]
struct Comparison {
    rounded: Vec<f64>,
    cuts: Vec<f64>,
}
impl Bundle {
    fn cuts(&self, known: f64) -> Vec<f64> {
        self.selected
            .iter()
            .map(|&i| self.cutoffs.get(i).copied().unwrap_or(known))
            .collect()
    }
}
struct Trained {
    importances: Vec<Vec<Option<f64>>>,
    execution: execution::Plan,
    bundle: Bundle,
    report: serde_json::Value,
    oof: Vec<Vec<f64>>,
    full: Vec<Vec<f64>>,
    metrics: evaluation::Measures,
    members: Vec<archive::Member>,
}
fn write_samples(dir: &Path, rows: &[Record], trained: &Trained) -> Result<()> {
    let bundle = &trained.bundle;
    let mut w = csv::Writer::from_path(dir.join("samples.csv"))?;
    let mut h = [
        "pixel_id",
        "source_row",
        "longitude",
        "latitude",
        "response",
        "fold",
    ]
    .map(str::to_string)
    .to_vec();
    h.extend(bundle.variables.iter().map(|v| format!("var_{v}")));
    h.extend(bundle.names.iter().map(|v| format!("oof_{v}")));
    h.push("oof_ensemble".into());
    h.extend(bundle.names.iter().map(|v| format!("full_{v}")));
    w.write_record(h)?;
    for (i, r) in rows.iter().enumerate() {
        let mut line = vec![
            r.id.to_string(),
            r.source.map(|n| n.to_string()).unwrap_or_default(),
            if r.lon.is_finite() {
                r.lon.to_string()
            } else {
                String::new()
            },
            if r.lat.is_finite() {
                r.lat.to_string()
            } else {
                String::new()
            },
            r.y.to_string(),
            r.fold.to_string(),
        ];
        line.extend(r.x.iter().map(f64::to_string));
        line.extend(trained.oof.iter().chain(&trained.full).map(|pred| {
            if pred[i].is_finite() {
                pred[i].to_string()
            } else {
                String::new()
            }
        }));
        w.write_record(line)?;
    }
    w.flush()?;
    Ok(())
}

struct Preview {
    width: usize,
    height: usize,
    colors: Vec<u32>,
}
fn project(
    p: &Project,
    model: &Bundle,
    paths: &[PathBuf],
    out: &Path,
    now: Option<&Path>,
    progress: &Progress,
) -> Result<Preview> {
    if table::csv(paths) {
        return table::project(p, model, &paths[0], out, progress);
    }
    if paths.is_empty() && !p.table_columns.is_empty() {
        return table::project(p, model, &p.observations, out, progress);
    }
    render_grid(p, model, paths, out, now, progress, false)
}
fn render_grid(
    p: &Project,
    model: &Bundle,
    paths: &[PathBuf],
    out: &Path,
    now: Option<&Path>,
    progress: &Progress,
    from_stack: bool,
) -> Result<Preview> {
    let mut stack = Data::read_layers(paths, p, if from_stack { 128 } else { 24 })?;
    if (!from_stack && stack.names != model.variables)
        || (from_stack && stack.names.len() != model.names.len())
    {
        return Err("环境变量名称或顺序与训练时不同".into());
    }
    let g = &stack.grid;
    let baseline_file = if p.binary() {
        "binary.tif"
    } else {
        "prediction.tif"
    };
    let ordinal = p.response == "ordinal";
    let mut baseline = now
        .filter(|_| ordinal || p.binary())
        .map(|d| Layer::open(&d.join(baseline_file)))
        .transpose()?;
    let mut mask = p.mask.as_deref().map(Layer::open).transpose()?;
    if let Some(m) = mask.as_mut() {
        m.align(g, &p.alignment, true)?
    }
    let compare = baseline.as_ref().is_some_and(|l| l.grid == *g);
    let mut products = model.names.clone();
    if p.factor() {
        products.extend(["mode", "frequency", "prediction", "clamping"].map(str::to_string))
    } else if !p.binary() {
        products.extend(
            [
                "mean",
                "median",
                "weighted",
                "cv",
                "lower",
                "upper",
                "prediction",
                "clamping",
            ]
            .map(str::to_string),
        )
    } else {
        products.extend(
            [
                "mean",
                "median",
                "weighted",
                "committee",
                "cv",
                "lower",
                "upper",
                "probability",
                "binary",
                "filtered",
                "clamping",
                "EMciInf",
                "EMciSup",
                "EMcv",
            ]
            .map(str::to_string),
        );
    }
    if p.binary() && model.comparison.is_some() {
        products.extend(["reference_weighted", "reference_committee"].map(str::to_string));
    }
    if p.binary() && model.names.len() <= 24 {
        for name in &model.names {
            products.extend([format!("{name}_binary"), format!("{name}_filtered")]);
        }
    }
    if compare {
        products.push("change".to_string());
        if ordinal {
            products.push("difference".into())
        }
    }
    if from_stack {
        products.retain(|v| v != "clamping");
    }
    let mut available = if from_stack && p.ensemble_na_rm {
        projection::available::headers(p, &mut products);
        Some(projection::available::Plan::new(p, model)?)
    } else {
        None
    };
    let scaled = if p.projection_on_0_1000 {
        2
    } else if p.projection_digits.is_some() {
        4
    } else {
        0
    };
    let mem = g.width as u64
        * g.height as u64
        * (products.len() as u64 * 4 + scaled * (model.names.len() as u64 + 1));
    if mem > 128 * 1024u64.pow(3) {
        return Err("输出估算超过 128 GiB，请缩小研究区".into());
    }
    fs::create_dir(out)?;
    let mut files = products
        .iter()
        .map(|name| File::create(out.join(format!("{name}.tif"))).map(BufWriter::new))
        .collect::<std::io::Result<Vec<_>>>()?;
    let mut encoders = files
        .iter_mut()
        .map(|f| TiffEncoder::new(f))
        .collect::<tiff::TiffResult<Vec<_>>>()?;
    let mut imgs = Vec::new();
    for enc in &mut encoders {
        let mut img = enc.new_image::<Gray32Float>(g.width, g.height)?;
        img.rows_per_strip(1)?;
        let tags = img.encoder();
        tags.write_tag(Tag::ModelPixelScaleTag, &[g.dx, g.dy, 0.][..])?;
        tags.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., g.x, g.y, 0.][..])?;
        tags.write_tag(
            Tag::GeoKeyDirectoryTag,
            &[
                1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
            ][..],
        )?;
        tags.write_tag(Tag::GdalNodata, "-9999")?;
        imgs.push(img)
    }
    let stride = g.width.div_ceil(480).max(g.height.div_ceil(256));
    let (width, height) = (
        g.width.div_ceil(stride) as usize,
        g.height.div_ceil(stride) as usize,
    );
    let mut colors = vec![0xedefee; width * height];
    let mut rows = vec![vec![-9999f32; g.width as usize]; products.len()];
    let mut change = Range::default();
    let mut areas = [0.; 4];
    let mut valid = 0u64;
    let mut valid_members = vec![0u64; model.names.len()];
    let mut source_columns: Vec<Option<usize>> = vec![None; products.len()];
    if from_stack {
        for (i, prod) in products.iter().enumerate() {
            source_columns[i] = model.names.iter().position(|name| {
                prod == name
                    || prod == &format!("{name}_binary")
                    || prod == &format!("{name}_filtered")
            });
        }
    }
    let cuts = model.cuts(p.cutoff);
    let ci = ensemble::critical(model.selected.len(), p.alpha)?;
    let ref_ci = ensemble::biomod_critical(model.selected.len(), p.alpha)?;
    let mut scores = Vec::with_capacity(model.fits.len());
    let mut kept = Vec::with_capacity(model.selected.len());
    cells(&mut stack.layers, g, |id, x| {
        let y = id / g.width;
        if id % g.width == 0 && y % 32 == 0 {
            progress.step(format!(
                "栅格投影  {}  {} / {}",
                out.file_name().unwrap_or_default().to_string_lossy(),
                y + 1,
                g.height
            ))?;
        }
        let col = (id % g.width) as usize;
        let keep = if let Some(m) = mask.as_mut() {
            m.row(y)?[col] > 0.
        } else {
            true
        };
        let mut preview = None;
        if let Some(plan) = available.as_mut().filter(|_| keep) {
            preview = plan.grid(x, col, &mut rows, &mut valid_members)?;
            valid += u64::from(preview.is_some());
        } else if keep && (from_stack || x.iter().all(|v| v.is_finite())) {
            let complete = !from_stack || model.selected.iter().all(|&i| x[i].is_finite());
            let weights = model.reference.as_ref().unwrap_or(&model.weights);
            let weighted = complete
                || (!weights.is_empty()
                    && model
                        .selected
                        .iter()
                        .zip(weights)
                        .all(|(&i, &w)| w == 0. || x[i].is_finite()));
            let active = if p.ensemble == "EMwmean" {
                weighted
            } else {
                complete
            };
            if active {
                valid += 1
            }
            scores.clear();
            kept.clear();
            if from_stack {
                // 缺失位置的临时零值仅供向量运算。按每个输出的实际贡献者分别写入无数据。
                for (i, &value) in x.iter().enumerate() {
                    if value.is_finite() {
                        valid_members[i] += 1;
                        scores.push(value)
                    } else {
                        scores.push(0.)
                    }
                }
            } else {
                for fit in &model.fits {
                    scores.push(fit.predict(x))
                }
            }
            for &i in &model.selected {
                kept.push(scores[i])
            }

            let clamped = if from_stack {
                -9999.
            } else {
                x.iter()
                    .zip(&model.ranges)
                    .filter(|(v, (a, b))| *v < a || *v > b)
                    .count() as f64
            };
            archive::verify_values(p, &scores)?;
            if from_stack {
                projection::check_stack(p, model, &scores)?;
            }
            let probability = if p.factor() {
                let (cls, frequency) =
                    ensemble::vote(&kept.iter().map(|v| *v as usize).collect::<Vec<_>>())?;
                scores.extend([cls as f64, frequency, cls as f64, clamped]);
                cls as f64
            } else {
                let mut e = ensemble::statistics(&kept, &model.weights, &cuts, ci)?;
                if p.binary() {
                    e.weighted = ensemble::weighted_prediction(&kept, &model.weights, true)?;
                }
                if let Some(reference) = &model.reference {
                    e.weighted = if reference.is_empty() {
                        -9999.
                    } else {
                        ensemble::weighted_prediction(&kept, reference, p.binary())?
                    };
                }
                let probability = e.pick(&p.ensemble).ok_or("集成方法无效")?;
                if !p.binary() {
                    scores.extend([
                        e.mean,
                        e.median,
                        e.weighted,
                        e.cv.unwrap_or(-9999.),
                        e.lower.unwrap_or(-9999.),
                        e.upper.unwrap_or(-9999.),
                        probability,
                        clamped,
                    ]);
                } else {
                    // 栅格按已保存的 Float32 概率判定，旧栈重读时阈值边界保持一致。
                    let probability = f64::from(probability as f32);
                    let binary = evaluation::threshold(probability, p.cutoff, false);
                    scores.extend([
                        e.mean,
                        e.median,
                        e.weighted,
                        e.committee,
                        e.cv.unwrap_or(-9999.),
                        e.lower.unwrap_or(-9999.),
                        e.upper.unwrap_or(-9999.),
                        probability,
                        binary,
                        evaluation::threshold(probability, p.cutoff, true),
                        clamped,
                    ]);
                    if let Some(c) = ref_ci {
                        let sd = (kept.iter().map(|v| (v - e.mean).powi(2)).sum::<f64>()
                            / (kept.len() - 1) as f64)
                            .sqrt();
                        scores.extend([
                            (e.mean - c * sd).round_ties_even().max(0.),
                            (e.mean + c * sd).round_ties_even().min(1.),
                            if e.mean != 0. {
                                100. * sd / e.mean
                            } else {
                                -9999.
                            },
                        ]);
                    } else {
                        scores.extend([-9999.; 3]);
                    }
                    if let Some(aux) = &model.comparison {
                        let rounded = aux
                            .rounded
                            .iter()
                            .zip(&kept)
                            .map(|(w, x)| w * x)
                            .sum::<f64>();
                        let vote = aux.cuts.iter().zip(&kept).filter(|(t, x)| x >= t).count()
                            as f64
                            / kept.len() as f64;
                        // 对照口径只作复核，舍入造成的越界不输出为合法概率。
                        scores.push(
                            if !aux.rounded.is_empty() && (0.0..=1.0).contains(&rounded) {
                                rounded
                            } else {
                                -9999.
                            },
                        );
                        scores.push(vote);
                    }
                    if model.names.len() <= 24 {
                        for i in 0..model.names.len() {
                            let t = model.cutoffs.get(i).copied().unwrap_or(p.cutoff);
                            let score = f64::from(scores[i] as f32);
                            scores.extend([
                                evaluation::threshold(score, t, false),
                                evaluation::threshold(score, t, true),
                            ]);
                        }
                    }
                    if compare {
                        let v = baseline.as_mut().ok_or("基准栅格缺失")?.row(y)?[col];
                        if v.is_finite() {
                            let delta = change.observe(v >= 0.5, binary >= 0.5);
                            scores.push(delta as f64);
                            let north = (g.y - y as f64 * g.dy).to_radians();
                            let south = north - g.dy.to_radians();
                            areas[(delta + 2) as usize] += 6371.0088f64.powi(2)
                                * g.dx.to_radians()
                                * (north.sin() - south.sin()).abs();
                        }
                    }
                }
                probability
            };
            if compare && ordinal {
                let original = baseline.as_mut().ok_or("缺少基准图")?.row(y)?[col];
                if original.is_finite() {
                    let delta = change.ordinal(original as usize, probability as usize);
                    scores.push(delta as f64);
                    scores.push(probability - original);
                    let north = (g.y - y as f64 * g.dy).to_radians();
                    let south = north - g.dy.to_radians();
                    areas[(delta + 2) as usize] += 6371.0088_f64.powi(2)
                        * g.dx.to_radians()
                        * (north.sin() - south.sin()).abs();
                }
            }
            if from_stack {
                let clamp_col = model.names.len()
                    + if p.factor() {
                        3
                    } else if p.binary() {
                        10
                    } else {
                        7
                    };
                scores.remove(clamp_col);
            }
            for (i, &s) in scores.iter().enumerate() {
                if from_stack {
                    let keep = match source_columns[i] {
                        Some(j) => x[j].is_finite(),
                        None => match products[i].as_str() {
                            "weighted" => weighted,
                            "binary" | "filtered" | "probability" | "prediction" => active,
                            _ => complete,
                        },
                    };
                    if !keep {
                        continue;
                    }
                }
                if !(s as f32).is_finite() {
                    return Err("SDMFLOW_NONFINITE_PROJECTION".into());
                }
                rows[i][col] = s as f32
            }
            if active {
                preview = Some(probability);
            }
        }
        if let Some(probability) =
            preview.filter(|_| y.is_multiple_of(stride) && col.is_multiple_of(stride as usize))
        {
            let probability = if p.binary() {
                probability
            } else if p.factor() {
                (probability + 1.) / (probability + 2.)
            } else {
                probability.max(0.) / (1. + probability.max(0.))
            };
            let tone = |a: f64, b: f64| (a + probability * (b - a)).round() as u32;
            colors[(y / stride) as usize * width + col / stride as usize] =
                tone(247., 6.) << 16 | tone(239., 102.) << 8 | tone(197., 94.);
        }
        if col + 1 == g.width as usize {
            for (img, row) in imgs.iter_mut().zip(rows.iter_mut()) {
                img.write_strip(row)?;
                row.fill(-9999.)
            }
        }
        Ok(())
    })?;
    if valid == 0 && !valid_members.iter().any(|&v| v > 0) {
        return Err("投影情景没有有效像元".into());
    }
    for img in imgs {
        img.finish()?
    }
    drop(encoders);
    for f in &mut files {
        f.flush()?
    }
    if compare {
        let stats = projection::describe(&change, areas, ordinal);
        fs::write(out.join("range.json"), serde_json::to_vec_pretty(&stats)?)?;
    }
    fs::write(
        out.join("layers.json"),
        serde_json::to_vec_pretty(
            &json!({"outputs":products,"valid_pixels":valid,"input_layers":paths,"physical_transforms":stack.layers.iter().map(|l|json!({"scale":l.transform.scale,"offset":l.transform.offset})).collect::<Vec<_>>(),"extent":[g.x,g.y-g.height as f64*g.dy,g.x+g.width as f64*g.dx,g.y],"grid_template":p.template,"output_epsg":4326,"input_epsg":stack.layers.iter().map(|l|l.projection.as_ref().map_or(4326,|c|c.epsg)).collect::<Vec<_>>(),
        "prediction_stack":from_stack,"stack_policy":available.as_ref().map(|_|projection::available::policy(p,model,true)),"member_valid_pixels":from_stack.then_some(valid_members),"range_comparison":if compare&&change.loss+change.stable_pres+change.stable_abs+change.gain==0{"no_common_cells"}else if compare{"aligned"}else if now.is_some(){"different_grid"}else{"baseline"}}),
        )?,
    )?;
    Ok(Preview {
        width,
        height,
        colors,
    })
}

pub fn execute(p: &Project, out: &Path) -> Result<Summary> {
    run_with(p, out, &Progress::default())
}
pub fn run_with(p: &Project, out: &Path, progress: &Progress) -> Result<Summary> {
    let _precision = execution::numeric_context();
    p.validate()?;
    projection::preflight(p)?;
    progress.step("核对输入与文件摘要")?;
    if out.try_exists()? {
        return Err("结果目录已存在，请选择新位置".into());
    }
    let mut job = p.clone();
    job.prediction_stacks.clear();
    job.projection_members.clear();
    portable::absolute_inputs(&mut job)?;
    splits::check_input(&job)?;
    job.cv_repetitions = splits::count(&job)?;
    background::resolve(&mut job);
    job.validate()?;
    if job.pa_repetitions > 1 || job.cv_repetitions > 1 {
        return repeats(&job, out, progress);
    }
    let column = job.cv_column;
    splits::resolve(&mut job, column);
    run_one(&job, out, out, progress)
}
struct PreparedData {
    env_audit: environment::Audit,
    design: spatial_cv::Design,
    rows: Vec<Record>,
    external: Vec<Record>,
    names: Vec<String>,
    n_pres: usize,
    dropped: Vec<(usize, &'static str)>,
    k: usize,
    protected: Vec<u32>,
    excluded_tests: Vec<(usize, &'static str)>,
}

fn export_exclusions(
    root: &Path,
    train: &[(usize, &'static str)],
    test: &[(usize, &'static str)],
) -> Result<()> {
    if !train
        .iter()
        .chain(test)
        .any(|e| e.1 == "missing_environment")
    {
        return Ok(());
    }
    let mut out = csv::Writer::from_path(root.join("excluded_environment.csv"))?;
    out.write_record(["dataset", "source_row", "reason"])?;
    for (role, entries) in [("calibration", train), ("evaluation", test)] {
        for (line, reason) in entries.iter().filter(|e| e.1 == "missing_environment") {
            out.serialize((role, line, reason))?
        }
    }
    out.flush()?;
    Ok(())
}
struct Samples {
    env_audit: environment::Audit,
    rows: Vec<Record>,
    external: Vec<Record>,
    names: Vec<String>,
    width: Option<u32>,
    dropped: Vec<(usize, &'static str)>,
    excluded_tests: Vec<(usize, &'static str)>,
}

fn read_samples(p: &Project, progress: &Progress) -> Result<Samples> {
    progress.step("提取环境变量与采样")?;
    let mut data = if p.layers.is_empty() {
        None
    } else {
        Some(Data::open(&p.layers, p)?)
    };
    let mut dropped = Vec::new();
    let mut env_audit = environment::Audit::default();
    let mut excluded_tests = Vec::new();
    let external = if let Some(path) = &p.evaluation {
        let mut ev = p.clone();
        ev.observations = path.clone();
        ev.evaluation = None;
        ev.calibration_column = None;
        if p.binary() {
            ev.response = "binary".into()
        }
        ev.pseudo_absence = "random".into();
        ev.thin_km = 0.;
        ev.env_filter.clear();
        ev.env_keep = "first".into();
        ev.env_seed = None;
        ev.deduplicate = false;
        ev.cv = if enmeval::input_options(p).is_some() {
            "enm_testing"
        } else {
            "kfold"
        }
        .into();
        ev.weights = "uniform".into();
        if let Some(d) = data.as_mut() {
            sample(
                &ev,
                d,
                &mut excluded_tests,
                progress,
                &HashSet::new(),
                &mut Default::default(),
            )?
        } else {
            table::observations(&ev, &mut excluded_tests, progress, &mut Default::default())?
        }
    } else {
        Vec::new()
    };
    if p.evaluation.is_some() && external.is_empty() {
        return Err("SDMFLOW_EMPTY_EVALUATION: 独立评估表没有有效记录".into());
    }
    let occupied = external.iter().map(|r| r.id).collect::<HashSet<_>>();
    let mut rows = if let Some(d) = data.as_mut() {
        sample(p, d, &mut dropped, progress, &occupied, &mut env_audit)?
    } else {
        let rows = table::observations(p, &mut dropped, progress, &mut env_audit)?;
        if !external.is_empty() {
            // Both partitions must use the same identity, even when just one CSV has coordinates.
            let spatial = rows
                .iter()
                .chain(&external)
                .all(|r| r.lon.is_finite() && r.lat.is_finite());
            let bits = |x: f64| if x == 0. { 0 } else { x.to_bits() };
            let key = |r: &Record| {
                if spatial {
                    let lon = if r.lon == -180. { 180. } else { r.lon };
                    vec![bits(lon), bits(r.lat)]
                } else {
                    r.x.iter().copied().map(bits).collect()
                }
            };
            let candidates = external.iter().map(key).collect::<HashSet<_>>();
            if rows.iter().any(|r| {
                (enmeval::input_options(p).is_none() || r.y == 1.) && candidates.contains(&key(r))
            }) {
                return Err("SDMFLOW_EVALUATION_OVERLAP".into());
            }
        }
        rows
    };
    if rows.is_empty() {
        return Err("SDMFLOW_EMPTY_INPUT: 没有可用环境记录".into());
    }
    if p.reference_sampling
        && p.response == "presence"
        && p.background_sizes
            .iter()
            .any(|&n| n != p.background_sizes[0])
        && rows.iter().all(|r| r.lon.is_finite() && r.lat.is_finite())
    {
        rows.sort_by(|a, b| {
            b.y.total_cmp(&a.y).then_with(|| {
                if a.y == 1. {
                    a.source.cmp(&b.source)
                } else {
                    a.lon
                        .total_cmp(&b.lon)
                        .then_with(|| a.lat.total_cmp(&b.lat))
                }
            })
        });
    }
    let width = data.as_ref().map(|d| d.grid.width);
    let names = data.map_or_else(|| p.table_columns.clone(), |d| d.names);
    diagnostics::check_variables(p, &names)?;
    Ok(Samples {
        env_audit,
        rows,
        external,
        names,
        width,
        dropped,
        excluded_tests,
    })
}
fn collect_samples(p: &Project, progress: &Progress) -> Result<PreparedData> {
    let Samples {
        env_audit,
        mut rows,
        external,
        names,
        mut dropped,
        excluded_tests,
        ..
    } = read_samples(p, progress)?;
    let (k, mut design) = spatial_cv::split(p, &names, &mut rows)?;
    design.check_external(p, &external)?;
    let mut protected = background::protect_levels(p, &names, &mut rows)?;
    design.exclude(p, &mut rows, &mut dropped, &mut protected, k, progress)?;
    let n_pres = if p.binary() {
        rows.iter().filter(|r| r.y == 1.).count()
    } else {
        0
    };
    Ok(PreparedData {
        env_audit,
        design,
        rows,
        external,
        names,
        n_pres,
        dropped,
        excluded_tests,
        k,
        protected,
    })
}
fn run_one(p: &Project, out: &Path, cache_location: &Path, progress: &Progress) -> Result<Summary> {
    progress.reused.store(0, Ordering::Relaxed);
    progress.reused_full.store(0, Ordering::Relaxed);
    let species = splits::check_input(p)?;
    let hashes = sources(p)?;
    let cache = Cache::new(cache_location, p, &hashes)?;
    let PreparedData {
        env_audit,
        design,
        rows,
        external,
        names,
        n_pres,
        dropped,
        excluded_tests,
        k,
        protected,
    } = collect_samples(p, progress)?;
    design.check(p, &names, &rows, k)?;
    background::check_levels(p, &names, &rows, &external)?;
    let transaction = tempfile::Builder::new()
        .prefix(".partial-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let stage = transaction.path().to_path_buf();
    export_exclusions(&stage, &dropped, &excluded_tests)?;
    env_audit.write(&stage)?;
    screening::export(&stage, p, &names, &rows, k, true, &design)?;
    let support = applicability::fit(p, &names, &rows, progress)?;
    let mut trained = training::build(
        &stage, &external, p, &rows, &names, k, progress, &cache, &design,
    )?;
    fs::write(stage.join("project.json"), serde_json::to_vec_pretty(&p)?)?;
    fs::write(
        stage.join("metrics.json"),
        serde_json::to_vec_pretty(&trained.report)?,
    )?;
    fs::write(
        stage.join("models.json"),
        serde_json::to_vec(&trained.bundle)?,
    )?;
    let bundle: Bundle = serde_json::from_slice(&fs::read(stage.join("models.json"))?)?;
    for (j, f) in bundle.fits.iter().enumerate() {
        if rows.iter().zip(&trained.full[j]).any(|(r, expected)| {
            let y = f.predict(&r.x);
            !y.is_finite() || (y - expected).abs() > 1e-10
        }) {
            return Err("SDMFLOW_RELOAD_MISMATCH".into());
        }
    }
    trained.bundle = bundle;
    write_samples(&stage, &rows, &trained)?;
    prepare::masks(&stage.join("calibration.csv"), p, &rows, k, &design)?;
    design.write(&stage, p, &rows, k, progress)?;
    background::write_rows(&stage, &rows, p, &protected)?;
    groups::independent(p, &stage, &external, &rows, &trained.bundle)?;
    analysis(p, &stage, &rows, &trained, progress)?;
    let preview = projection::render_training(p, &trained.bundle, &stage, progress)?;
    projection::finish_training(p, &trained.bundle, &stage, None, progress)?;
    applicability::publish(p, &names, &stage, support.as_ref(), progress)?;
    climate::publish(p, &stage, progress)?;
    progress.step("生成模型诊断与图表")?;
    diagnostics::write_rows(&stage, &rows, &trained, p)?;
    statistics::write_single(&stage, p, &species, &trained, progress)?;
    let odmap = diagnostics::protocol(&stage, p, &trained, &species, &rows, external.len())?;
    figures::write_all(p, &stage, &rows, &trained, &odmap)?;
    if cache_location == out && p.wants_blends() {
        ensemble_review::link(&stage)?;
        let path = stage.join("metrics.json");
        let mut doc = archive::json_file(&path)?;
        doc["ensemble"]["scope"] = json!("base");
        doc["ensemble"]["selection_index"] = json!("ensembles/index.json");
        fs::write(path, serde_json::to_vec_pretty(&doc)?)?;
    }
    convergence::training(&stage, &trained.report)?;
    let outputs = archive::checksums(&stage)?;
    let model_sha = checksum(&stage.join("models.json"))?;
    let project_sha = checksum(&stage.join("project.json"))?;
    for m in trained.members.iter_mut().filter(|m| m.fold == 0) {
        m.hash = model_sha.clone();
    }
    fs::write(
        stage.join("catalog.json"),
        serde_json::to_vec_pretty(&json!({"version":1,"members":trained.members}))?,
    )?;

    progress.step("复核输入与产物")?;
    if hashes != sources(p)? {
        return Err("SDMFLOW_SOURCE_CHANGED".into());
    }
    fs::write(
        stage.join("audit.json"),
        serde_json::to_vec_pretty(
            &json!({"summary_sha256":outputs,"execution":trained.execution,"species":species,"catalog_sha256":checksum(&stage.join("catalog.json"))?,"model_sha256":model_sha,"project_sha256":project_sha,"reused_folds":progress.reused.load(Ordering::Relaxed),"reused_full":progress.reused_full.load(Ordering::Relaxed),"input_sha256":hashes,"excluded":dropped,"excluded_evaluation":excluded_tests,"n_observations":rows.len(),"n_presences":p.binary().then_some(n_pres),
        "n_negative":p.binary().then_some(rows.len()-n_pres),"training_only_for_levels":protected,"aggregation":p.aggregation,"reference_sampling":p.reference_sampling,"requested_background":if p.response=="presence"{Some(p.background)}else{None},"folds":k,"status":"complete"}),
        )?,
    )?;
    if cache_location == out && p.wants_blends() {
        blends::generate(p, &stage, &stage, &[], progress)?;
        projection::children(&stage, vec![])?;
    }
    progress.check()?;
    archive::seal(&stage, "audit.json", progress)?;
    progress.check()?;
    fs::rename(&stage, out)?;
    Ok(Summary {
        presences: n_pres,
        background: rows.len() - n_pres,
        metrics: trained.metrics,
        width: preview.width,
        height: preview.height,
        preview: preview.colors,
    })
}
use sha2::{Digest, Sha256};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};

#[derive(Clone, Default)]
pub struct Progress {
    cancelled: Arc<AtomicBool>,
    message: Arc<Mutex<String>>,
    reused: Arc<AtomicUsize>,
    reused_full: Arc<AtomicUsize>,
}
impl Progress {
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release)
    }
    pub fn current(&self) -> String {
        self.message.lock().map(|s| s.clone()).unwrap_or_default()
    }
    fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("SDMFLOW_CANCELLED  已取消，完成的折会在重跑时复用".into());
        }
        Ok(())
    }
    fn step(&self, text: impl Into<String>) -> Result<()> {
        self.check()?;
        if let Ok(mut s) = self.message.lock() {
            *s = text.into();
        }
        Ok(())
    }
}

fn fitting_files(p: &Project) -> impl Iterator<Item = &PathBuf> {
    std::iter::once(&p.observations)
        .chain(p.layers.iter())
        .chain(p.priority_masks.iter())
        .chain(p.bias_layer.iter())
        .chain(p.mask.iter())
        .chain(p.template.iter())
        .chain(p.evaluation.iter())
        .chain(p.enmeval.iter().filter_map(|o| o.background_file.as_ref()))
}

fn sources(p: &Project) -> Result<BTreeMap<PathBuf, String>> {
    let mut map = BTreeMap::new();
    for path in fitting_files(p).chain(p.scenarios.values().flatten()) {
        map.insert(path.clone(), checksum(path)?);
    }
    Ok(map)
}

struct Cache {
    path: PathBuf,
    key: String,
}
// Defaults are conservative: a new setting invalidates a fit unless explicitly excluded.
fn fit_identity(p: &Project, hashes: &BTreeMap<PathBuf, String>) -> Result<Vec<u8>> {
    let mut model = p.clone();
    model.workers = 1;
    model.scenarios.clear();
    model.binary_metrics.clear();
    model.filter_metrics.clear();
    model.range_pairs.clear();
    model.projection_members.clear();
    model.prediction_stacks.clear();
    model.odmap.clear();
    model.ensemble_rules.clear();
    model.group_diagnostics = None;
    model.enmeval = None;
    model.biomod = None;
    model.ensemble_na_rm = false;
    model.projection_on_0_1000 = false;
    model.projection_digits = None;
    model.user_scores.clear();
    model.chosen_members.clear();
    model.curve_fixed.clear();
    model.curve_points = 0;
    model.surface_points = 0;
    model.bivariate = false;
    model.aoa = false;
    model.climate_groups.clear();
    model.aoa_options = None;
    model.importance_reps = 0;
    model.importance_variables.clear();
    model.curve_variables.clear();
    model.diagnostic_models.clear();
    let inputs = fitting_files(&model)
        .map(|path| hashes.get(path).ok_or("SDMFLOW_MISSING_FIT_INPUT"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for path in std::iter::once(&mut model.observations)
        .chain(&mut model.layers)
        .chain(&mut model.priority_masks)
        .chain(&mut model.bias_layer)
        .chain(&mut model.mask)
        .chain(&mut model.template)
        .chain(&mut model.evaluation)
    {
        *path = path.components().collect();
    }
    Ok(serde_json::to_vec(&(&model, inputs))?)
}

const CACHE_INPUTS: &[(&str, [u8; 32])] = include!(concat!(env!("OUT_DIR"), "/cache_inputs.rs"));
impl Cache {
    fn new(out: &Path, p: &Project, hashes: &BTreeMap<PathBuf, String>) -> Result<Self> {
        let mut digest = Sha256::new();
        digest.update(fit_identity(p, hashes)?);
        digest.update(env!("CARGO_PKG_VERSION").as_bytes());
        for &(path, code) in CACHE_INPUTS {
            digest.update((path.len() as u64).to_le_bytes());
            digest.update(path.as_bytes());
            digest.update((code.len() as u64).to_le_bytes());
            digest.update(code);
        }
        let key = format!("{:x}", digest.finalize());
        let folder = out.parent().ok_or("输出路径无效")?.join(".sdmflow-cache");
        for dir in [&folder, &folder.join(&key)] {
            if let Ok(meta) = fs::symlink_metadata(dir) {
                if meta.is_symlink() || !meta.is_dir() {
                    return Err("检查点目录不可用".into());
                }
            } else {
                fs::create_dir(dir)?
            }
        }
        Ok(Self {
            path: folder.join(&key),
            key,
        })
    }
}

fn analysis(
    p: &Project,
    stage: &Path,
    samples: &[Record],
    trained: &Trained,
    progress: &Progress,
) -> Result<()> {
    let model = &trained.bundle;
    let mut curve = csv::Writer::from_path(stage.join("curves.csv"))?;
    curve.write_record(["model", "variable", "value", "prediction"])?;
    let mut report = String::from("# Sdmflow 建模记录\n\n");
    report.push_str(&format!("{} 个有效样本，{} 个环境变量。交叉验证使用 {}。集成方法为 {}。请按响应类型解释预测结果。\n\n",samples.len(),model.variables.len(),p.cv,p.ensemble));
    report.push_str(&settings::tuning_table(trained, false));
    let (key1, key2) = p.keys();
    report.push_str(&format!(
        "| 模型 | 折外 {key1} | 折外 {key2} | 纳入集成 |\n|---|---:|---:|---|\n"
    ));
    let mut means = Vec::new();
    let mut levels = BTreeMap::new();
    for (i, name) in model.variables.iter().enumerate() {
        let mut vals = samples.iter().map(|r| r.x[i]).collect::<Vec<_>>();
        vals.sort_by(f64::total_cmp);
        let v = if p.categorical.contains(name) {
            let mut counts = BTreeMap::<i64, usize>::new();
            for &v in &vals {
                *counts.entry(v as i64).or_default() += 1;
            }
            vals.dedup();
            levels.insert(i, vals);
            counts
                .into_iter()
                .rev()
                .max_by_key(|&(_, n)| n)
                .ok_or("空类别列")?
                .0 as f64
        } else {
            match p.curve_fixed.as_str() {
                "min" => vals[0],
                "max" => vals[vals.len() - 1],
                "median" => evaluation::quantile(&vals, 0.5),
                _ => vals.iter().sum::<f64>() / vals.len() as f64,
            }
        };
        means.push(v);
    }
    if p.bivariate {
        figures::surfaces(stage, model, &means, &levels, progress, p)?
    }
    for (idx, fit) in model.fits.iter().enumerate() {
        let name = &model.names[idx];
        let metrics = &trained.report[name]["out_of_fold"]["raw"];
        let display = |key: &str| {
            metrics[key]
                .as_f64()
                .map(|v| format!("{v:.5}"))
                .unwrap_or_else(|| "NA".to_string())
        };
        report.push_str(&format!(
            "| {name} | {} | {} | {} |\n",
            display(key1),
            display(key2),
            if model.selected.contains(&idx) {
                "是"
            } else {
                "否"
            }
        ));
        if !p.include_diagnostics(name) {
            continue;
        }
        for (j, var) in model.variables.iter().enumerate() {
            if !p.include_curve(var) {
                continue;
            }
            progress.step(format!(
                "{name} 变量分析  {} / {}",
                j + 1,
                model.variables.len()
            ))?;
            let (lo, hi) = model.ranges[j];
            let mut x = means.clone();
            let values = levels.get(&j).cloned().unwrap_or_else(|| {
                (0..p.curve_points)
                    .map(|i| {
                        if i + 1 == p.curve_points {
                            hi
                        } else {
                            lo + (hi - lo) * i as f64 / (p.curve_points - 1) as f64
                        }
                    })
                    .collect()
            });
            for v in values {
                x[j] = v;
                curve.serialize((name, var, x[j], fit.predict(&x)))?;
            }
        }
    }
    curve.flush()?;
    report.push_str(&format!(
        "\n响应类型为 {}，置换重复 {} 次。连续变量固定值策略为 {}，分类变量使用众数。\n",
        p.response, p.importance_reps, p.curve_fixed
    ));
    if p.binary() {
        report.push_str(&format!("\n二值阈值为 {}。若使用折外指标筛选模型或加权，集成指标仅供描述。范围变化基于两期共同有效区域，面积按球面近似计算。\n",p.cutoff));
    } else if p.factor() {
        report.push_str("\n类别编号从 0 开始。折外评价为宏平均，未定义的指标保留 NA。频率栅格为获选类别的模型票数占比。\n");
    }
    if p.scale_models {
        report.push_str(
            "\n已对二元模型的训练预测作 Probit 校准，SRE 除外。请在拟合清单核查各折系数。\n",
        );
    }
    report.push_str("\n查看[已拟合模型清单](fitted_models.csv)和[逐折评估](evaluations.csv)。\n");
    report.push_str("\n[分组均值、标准差、箱线图和指标说明](statistics.html)\n");
    fs::write(stage.join("report.md"), report)?;
    Ok(())
}

fn replicate(p: &Project, pa: usize, cv: usize) -> Project {
    let mut job = p.clone();
    if p.env_keep == "seeded" {
        job.env_seed = Some(p.env_seed.unwrap_or(p.seed));
    }
    job.cv_repetitions = 1;
    job.cv_column = cv + 1;
    job.pa_column = pa + 1;
    if !job.models_pa.is_empty() {
        job.models.retain(|algo| {
            p.models_pa
                .get(algo)
                .is_none_or(|assigned| assigned.contains(&(pa + 1)))
        });
        if !job.models.iter().any(|m| m == "GLM") {
            job.parameters.glm_tuning = None
        }
        if !job.models.iter().any(|m| m == "MAXENT") {
            job.parameters.maxent_tuning = None
        }
        job.models_pa.clear();
        job.grid.retain(|algo, _| job.models.contains(algo));
        job.search.retain(|algo, _| job.models.contains(algo));
    }
    if p.cv_repetitions > 1
        || p.response == "presence" && (p.reference_sampling || !p.background_sizes.is_empty())
    {
        job.cv_series_length = Some(p.cv_repetitions);
    }
    background::resolve(&mut job);
    splits::resolve(&mut job, cv + 1);
    job.pa_repetitions = 1;
    job.pa_seed = Some(
        p.pa_seed
            .unwrap_or(p.seed)
            .wrapping_add(if p.reference_sampling {
                0
            } else {
                pa as u64 * 1009
            })
            .max(1),
    );
    if !p.cv.starts_with("biomod_") {
        job.seed = p.seed.wrapping_add(cv as u64 * 10007).max(1);
    }
    job
}

fn repeats(p: &Project, out: &Path, progress: &Progress) -> Result<Summary> {
    let transaction = tempfile::Builder::new()
        .prefix(".partial-batch-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let stage = transaction.path().to_path_buf();
    let mut index = Vec::new();
    let mut summary = None;

    for pa in 0..p.pa_repetitions {
        for cv in 0..p.cv_repetitions {
            progress.check()?;
            let directory = format!("PA{}_RUN{}", pa + 1, cv + 1);
            let job = replicate(p, pa, cv);
            let name = stage.join(&directory);
            let job_summary = run_one(&job, &name, out, progress)?;
            let item = json!({"directory":directory,"pa":pa+1,"cv":cv+1,"models":job.models,"metrics":job_summary.metrics,"seed":job.seed,"background_seed":job.pa_seed});
            index.push(item);

            summary = Some(job_summary);
        }
    }
    if p.wants_blends() {
        blends::generate(p, &stage, &stage, &index, progress)?;
    } else {
        groups::grouped(&stage, p, &index, progress)?;
    }
    background::join(&stage, p)?;
    prepare::joined_masks(&stage, p, progress)?;
    statistics::write_batch(&stage, p, &index, progress)?;
    prepare::batch_report(&stage, p, &index)?;
    fs::write(stage.join("runs.json"), serde_json::to_vec_pretty(&index)?)?;
    fs::write(stage.join("project.json"), serde_json::to_vec_pretty(p)?)?;
    fs::write(
        stage.join("batch-audit.json"),
        serde_json::to_vec_pretty(
            &json!({"runs":checksum(&stage.join("runs.json"))?,"project":checksum(&stage.join("project.json"))?,"status":"complete"}),
        )?,
    )?;
    let mut s = summary.ok_or("空的重复任务")?;
    for (name, value) in &mut s.metrics {
        let v = index
            .iter()
            .filter_map(|item| item["metrics"][name].as_f64())
            .collect::<Vec<_>>();
        *value = (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
    }
    let mut w = csv::Writer::from_path(stage.join("summary.csv"))?;
    w.write_record(["pa", "cv", "metric", "value"])?;
    for row in &index {
        for metric in s.metrics.keys() {
            w.serialize((
                row["pa"].as_u64(),
                row["cv"].as_u64(),
                metric,
                row["metrics"][metric].as_f64(),
            ))?;
        }
    }
    w.flush()?;
    drop(w);
    fs::write(stage.join("report.md"),format!("# 重复任务\n\n[查看分组统计](statistics.html)\n\n已运行 {} 个伪缺失样本集，每组 {} 次交叉验证。每次任务目录均保存独立结果。summary.csv 是逐次评分，窗口显示跨任务平均指标和最后一次的栅格缩略图。\n",p.pa_repetitions,p.cv_repetitions))?;
    progress.check()?;
    if stage.join("ensembles/index.html").is_file() {
        ensemble_review::link(&stage)?;
    }
    convergence::batch(&stage, &index)?;
    projection::children(
        &stage,
        index
            .iter()
            .map(|v| {
                let id = v["directory"].as_str().unwrap().to_owned();
                (id.clone(), id)
            })
            .collect(),
    )?;
    archive::seal(&stage, "batch-audit.json", progress)?;
    progress.check()?;
    fs::rename(stage, out)?;
    Ok(s)
}

fn load_bundle(previous: &Path) -> Result<(Project, Bundle, serde_json::Value)> {
    let audit_file = previous.join("audit.json");
    let model_file = previous.join("models.json");
    let project_file = previous.join("project.json");
    if fs::metadata(&audit_file)?.len() > 64 * 1024 * 1024
        || fs::metadata(&model_file)?.len() > 512 * 1024 * 1024
    {
        return Err("模型文件过大".into());
    }
    let audit = archive::json_file(&audit_file)?;
    if audit["status"] != "complete"
        || audit["model_sha256"] != checksum(&model_file)?
        || audit["project_sha256"] != checksum(&project_file)?
    {
        return Err("SDMFLOW_CHECKSUM: 模型或工程文件发生改变".into());
    }
    let mut p = Project::load(&project_file)?;
    if audit["kind"] == "fold" && !p.factor() {
        p.ensemble = "EMmean".into()
    }
    let model: Bundle = serde_json::from_slice(&fs::read(model_file)?)?;
    if model.version != 1
        || model.cutoffs.iter().any(|v| !(0.0..=1.).contains(v))
        || model.weights.iter().any(|v| !v.is_finite() || *v < 0.)
        || (!model.cutoffs.is_empty() && model.cutoffs.len() != model.names.len())
        || !blends::valid_names(&p, &model, &audit)
        || model.names.len() != model.fits.len()
        || model.variables.len() != model.ranges.len()
        || model.selected.is_empty()
        || model.selected.len() != model.weights.len()
        || model.comparison.as_ref().is_some_and(|c| {
            !p.binary()
                || c.cuts.len() != model.selected.len()
                || (!c.rounded.is_empty() && c.rounded.len() != model.selected.len())
                || c.cuts
                    .iter()
                    .chain(&c.rounded)
                    .any(|x| !(0.0..=1.0).contains(x))
        })
        || model.selected.iter().any(|&i| i >= model.fits.len())
    {
        return Err("SDMFLOW_MODEL_FORMAT".into());
    }
    Ok((p, model, audit))
}
pub fn forecast(
    previous: &Path,
    layers: &[PathBuf],
    out: &Path,
    progress: &Progress,
) -> Result<Summary> {
    let _precision = execution::numeric_context();
    progress.step("检查已保存的模型和变量顺序")?;
    if out.try_exists()? {
        return Err("输出文件夹已存在".into());
    }
    let (mut p, model, audit) = load_bundle(previous)?;
    let transaction = tempfile::Builder::new()
        .prefix(".partial-forecast-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let path = transaction.path().to_path_buf();
    let mut sorted = vec![];
    if table::csv(layers) {
        sorted.push(layers[0].clone())
    } else {
        for name in &model.variables {
            let file = layers
                .iter()
                .find(|file| file.file_stem().and_then(|s| s.to_str()) == Some(name))
                .ok_or_else(|| format!("缺少变量 {name}"))?;
            sorted.push(file.clone());
        }
    }
    if sorted.len() != layers.len() {
        return Err("变量个数不匹配".into());
    }
    p.priority_masks.clear();
    p.bias_layer = None;
    p.mask = None;
    if table::csv(&sorted) {
        p.template = None;
    }
    let template_sha = archive::checked_template(previous, &audit, p.template.as_deref())
        .map_err(|e| format!("SDMFLOW_TEMPLATE: 投影模板与训练记录不符或无法核验 ({e})"))?;
    let has_baseline = !table::csv(&sorted)
        && !p.layers.is_empty()
        && !table::csv(&p.layers)
        && audit["kind"] != "fold"
        && (p.binary() || p.response == "ordinal");
    let baseline_file = if p.binary() {
        "current/binary.tif"
    } else {
        "current/prediction.tif"
    };
    let baseline = || {
        has_baseline
            .then(|| archive::checked_baseline(previous, &audit, baseline_file))
            .transpose()
            .map_err(|e| {
                format!("SDMFLOW_BASELINE: 原始基准图缺失或校验失败 {baseline_file} ({e})")
            })
    };
    let baseline_sha = baseline()?;
    let digests = sorted
        .iter()
        .map(|p| checksum(p))
        .collect::<Result<Vec<_>>>()?;
    let base = previous.join("current");
    let view = project(
        &p,
        &model,
        &sorted,
        &path.join("current"),
        has_baseline.then_some(base.as_path()),
        progress,
    )?;
    if audit["kind"] == "ensemble"
        || !p.binary_metrics.is_empty()
        || !p.filter_metrics.is_empty()
        || p.projection_on_0_1000
        || p.projection_digits.is_some()
    {
        projection::finish_forecast(previous, &mut p, &model, &path, &sorted, progress)?;
    }
    if baseline_sha != baseline()?
        || template_sha != p.template.as_deref().map(checksum).transpose()?
        || digests
            != sorted
                .iter()
                .map(|p| checksum(p))
                .collect::<Result<Vec<_>>>()?
    {
        return Err("SDMFLOW_SOURCE_CHANGED".into());
    }
    fs::write(
        path.join("forecast.json"),
        serde_json::to_vec_pretty(
            &json!({"layers":sorted,"sha256":digests,"template":p.template,"template_sha256":template_sha,"baseline":has_baseline.then_some(baseline_file),"baseline_sha256":baseline_sha,"trained_model":audit["model_sha256"],"status":"complete"}),
        )?,
    )?;
    progress.check()?;
    archive::seal(&path, "forecast.json", progress)?;
    progress.check()?;
    fs::rename(path, out)?;
    Ok(Summary {
        presences: 0,
        background: 0,
        metrics: BTreeMap::new(),
        width: view.width,
        height: view.height,
        preview: view.colors,
    })
}

pub fn reassemble(
    previous: &Path,
    p: &Project,
    layers: &[PathBuf],
    out: &Path,
    progress: &Progress,
) -> Result<()> {
    let _precision = execution::numeric_context();
    if !p.climate_groups.is_empty() {
        return Err("SDMFLOW_CLIMATE_REUSE: 多气候模式方差分解需与单模型共同训练并投影".into());
    }
    progress.step("核对已保存的模型目录和项目参数")?;
    if out.try_exists()? || layers.is_empty() {
        return Err("需要新的输出目录和预测变量".into());
    }
    // 先核对整份归档，防止混用批次、成员或评分数据。
    let batch = previous.join("batch-audit.json").try_exists()?;
    if batch != previous.join("runs.json").try_exists()? {
        return Err("SDMFLOW_BATCH_CHECKSUM".into());
    }
    let audit = archive::json_file(&previous.join(if batch {
        "batch-audit.json"
    } else {
        "audit.json"
    }))?;
    let field = if batch { "project" } else { "project_sha256" };
    if audit["status"] != "complete" || audit[field] != checksum(&previous.join("project.json"))? {
        return Err("SDMFLOW_PROJECT_CHECKSUM".into());
    }
    archive::verify_outputs(previous, &audit)?;
    let mut original = Project::load(&previous.join("project.json"))?;
    original.climate_groups.clear();
    original.ensemble = p.ensemble.clone();
    original.member_source = p.member_source.clone();
    original.em_by = p.em_by.clone();
    original.selection_metric = p.selection_metric.clone();
    original.ensemble_rules = p.ensemble_rules.clone();
    original.group_diagnostics = p.group_diagnostics.clone();
    original.selection_dataset = p.selection_dataset.clone();
    original.chosen_members = p.chosen_members.clone();
    original.user_scores = p.user_scores.clone();
    original.score_threshold = p.score_threshold;
    original.weight_decay = p.weight_decay;
    original.alpha = p.alpha;
    original.binary_metrics = p.binary_metrics.clone();
    original.filter_metrics = p.filter_metrics.clone();
    original.projection_on_0_1000 = p.projection_on_0_1000;
    original.projection_digits = p.projection_digits;
    original.range_pairs = p.range_pairs.clone();
    original.cutoff = p.cutoff;
    original.auto_threshold = p.auto_threshold;
    original.alignment = p.alignment.clone();
    original.priority_masks.clear();
    original.bias_layer = None;
    original.mask = None;
    original.template = if table::csv(layers) {
        None
    } else {
        p.template.clone()
    };
    original.scenarios = p.scenarios.clone();
    let runs = previous.join("runs.json");
    let index: Vec<serde_json::Value> = if runs.try_exists()? {
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(previous.join("batch-audit.json"))?)?;
        if info["runs"] != checksum(&runs)?
            || info["status"] != "complete"
            || runs.metadata()?.len() > 8 * 1024 * 1024
        {
            return Err("SDMFLOW_BATCH_CHECKSUM".into());
        }
        serde_json::from_slice(&fs::read(&runs)?)?
    } else {
        vec![]
    };
    original.validate()?;
    if layers.len() == 1 && table::csv(layers) {
        original.layers = layers.to_vec();
    } else {
        let variables = if original.layers.is_empty() {
            original.table_columns.clone()
        } else {
            original
                .layers
                .iter()
                .map(|p| {
                    p.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string()
                })
                .collect()
        };
        if variables.len() != layers.len() {
            return Err("模型与投影图层数不一致".into());
        }
        original.layers = variables
            .iter()
            .map(|n| {
                layers
                    .iter()
                    .find(|path| path.file_stem().and_then(|s| s.to_str()) == Some(n.as_str()))
                    .cloned()
                    .ok_or("投影变量名不匹配")
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
    }
    original.table_columns.clear();
    portable::absolute_inputs(&mut original)?;
    projection::preflight(&original)?;
    let temp = tempfile::Builder::new()
        .prefix(".partial-ensemble-")
        .tempdir_in(out.parent().ok_or("无效路径")?)?;
    let template_sha = original.template.as_deref().map(checksum).transpose()?;
    let inputs = original
        .layers
        .iter()
        .chain(original.scenarios.values().flatten())
        .map(|p| checksum(p))
        .collect::<Result<Vec<_>>>()?;
    blends::generate(&original, previous, temp.path(), &index, progress)?;
    if template_sha != original.template.as_deref().map(checksum).transpose()?
        || inputs
            != original
                .layers
                .iter()
                .chain(original.scenarios.values().flatten())
                .map(|p| checksum(p))
                .collect::<Result<Vec<_>>>()?
    {
        return Err("SDMFLOW_SOURCE_CHANGED".into());
    }
    fs::write(
        temp.path().join("assembly.json"),
        serde_json::to_vec_pretty(
            &json!({"source":previous,"configuration":original,"layer_sha256":inputs,"template_sha256":template_sha,"status":"complete"}),
        )?,
    )?;
    progress.check()?;
    projection::children(temp.path(), vec![])?;
    archive::seal(temp.path(), "assembly.json", progress)?;
    progress.check()?;
    fs::rename(temp.path(), out)?;
    Ok(())
}

#[cfg(test)]
mod cache_coverage {
    use sha2::{Digest, Sha256};

    #[test]
    fn checkpoint_fingerprint_excludes_views_and_command_dispatch() {
        for (path, _) in super::CACHE_INPUTS {
            assert!(!path.starts_with("src/native/"));
            assert!(!matches!(
                *path,
                "src/main.rs" | "src/atlas.rs" | "src/commands.rs"
            ));
        }
    }

    #[test]
    fn nested_tree_sources_are_part_of_the_cache_key() {
        for name in ["forest.rs", "gbm.rs", "histogram.rs", "poisson.rs"] {
            let suffix = format!("sdmflow-engine/src/trees/{name}");
            let (_, bytes) = super::CACHE_INPUTS
                .iter()
                .find(|(path, _)| path.ends_with(&suffix))
                .expect("missing tree source");
            assert_eq!(
                *bytes,
                <[u8; 32]>::from(Sha256::digest(
                    std::fs::read(
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("..")
                            .join(suffix)
                    )
                    .unwrap()
                ))
            );
        }
    }
}
