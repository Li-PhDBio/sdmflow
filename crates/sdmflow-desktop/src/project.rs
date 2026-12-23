mod diagnostics;
pub use archive::restore;
mod archive;
mod background;
mod blends;
mod figures;
mod groups;
mod partitions;
mod portable;
mod prepare;
mod settings;
pub use portable::{export_portable, recover_portable};
pub use prepare::{prepare, Preparation};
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

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    pub observations: PathBuf,
    pub evaluation: Option<PathBuf>,
    pub em_by: String,
    pub member_source: String,
    pub selection_metric: Option<String>,
    pub selection_dataset: String,
    pub score_threshold: Option<f64>,
    pub weight_decay: Option<f64>,
    pub chosen_members: Vec<String>,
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
    pub curve_points: usize,
    pub surface_points: usize,
    pub odmap: BTreeMap<usize, String>,
    pub table_columns: Vec<String>,
    pub mask: Option<PathBuf>,
    pub template: Option<PathBuf>,
    pub scenarios: BTreeMap<String, Vec<PathBuf>>,
    pub models: Vec<String>,
    pub tree: sdmflow_engine::trees::TreeOptions,
    pub response: String,
    pub cv: String,
    pub balance: String,
    pub folds: usize,
    pub seed: u64,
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
    pub thin_km: f64,
    pub deduplicate: bool,
    pub importance_reps: usize,
    pub pa_repetitions: usize,
    pub cv_repetitions: usize,
    pub pa_seed: Option<u64>,
    pub training_fraction: f64,
    pub tune: bool,
    pub parameters: sdmflow_engine::options::Parameters,
    pub grid: BTreeMap<String, Vec<f64>>,
    pub tuning_metric: Option<String>,
}
impl Default for Project {
    fn default() -> Self {
        Self {
            observations: PathBuf::new(),
            evaluation: None,
            em_by: "PA+run".into(),
            member_source: "full".into(),
            selection_metric: None,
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
            curve_points: 100,
            surface_points: 25,
            odmap: Default::default(),
            table_columns: vec![],
            mask: None,
            template: None,
            scenarios: BTreeMap::new(),
            tree: Default::default(),
            models: vec!["GLM".into(), "SRE".into()],
            response: "presence".into(),
            cv: "kfold".into(),
            balance: "presences".into(),
            folds: 5,
            seed: 42,
            background: 10000,
            background_sizes: vec![],
            models_pa: BTreeMap::new(),
            cv_series_length: None,
            reference_sampling: false,
            aggregation: 1,
            factor_priority: vec![],
            priority_masks: vec![],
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
            thin_km: 0.,
            deduplicate: false,
            importance_reps: 1,
            pa_repetitions: 1,
            cv_repetitions: 1,
            pa_seed: None,
            training_fraction: 0.8,
            tune: false,
            parameters: Default::default(),
            grid: Default::default(),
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
        if algo == "DNN" && self.dnn_recipe != "inherit" {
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
        self.member_source != "full"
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
    pub fn load_for_preparation(file: &Path) -> Result<Self> {
        Self::parse(file, true)
    }
    fn parse(file: &Path, preparing: bool) -> Result<Self> {
        if file.metadata()?.len() > 1024 * 1024 {
            return Err("工程文件超过 1 MiB".into());
        }
        let mut p: Self = serde_json::from_slice(&fs::read(file)?)?;
        let base = file.parent().ok_or("工程文件路径无效")?;
        if file
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("project.json"))
        {
            portable::check(base, &mut p)?;
        }
        for path in std::iter::once(&mut p.observations)
            .chain(p.layers.iter_mut())
            .chain(p.priority_masks.iter_mut())
            .chain(p.mask.iter_mut())
            .chain(p.template.iter_mut())
            .chain(p.evaluation.iter_mut())
            .chain(p.scenarios.values_mut().flatten())
        {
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
    fn validate_for(&self, preparing: bool) -> Result<()> {
        if !matches!(
            self.dnn_recipe.as_str(),
            "inherit" | "cito_default" | "cito_lower" | "selu_adam" | "selu_sgd" | "tanh_sgd"
        ) {
            return Err("SDMFLOW_DNN_RECIPE: 无效的 DNN 训练方式".into());
        }
        if self.reference_options && self.bigboss_options {
            return Err("SDMFLOW_OPTION_STRATEGY: 参考参数和 Bigboss 只能选一项".into());
        }
        self.parameters.validate()?;
        diagnostics::validate(self)?;
        background::validate(self)?;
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
        if !matches!(self.member_source.as_str(), "full" | "folds" | "both")
            || !matches!(
                self.selection_dataset.as_str(),
                "auto" | "calibration" | "validation" | "evaluation"
            )
            || self.weight_decay.is_some_and(|v| !v.is_finite() || v < 1.)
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
            let key = k.to_uppercase();
            if k.is_empty()
                || k.len() > 96
                || !k
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
                || matches!(key.as_str(), "CURRENT" | "CON" | "PRN" | "AUX" | "NUL")
                || key.starts_with("LPT")
                || key.starts_with("COM")
                || !seen.insert(key)
            {
                return Err("SDMFLOW_SCENARIO_NAME".into());
            }
        }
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
            || names.len() > 24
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
                || matches!(p.cv.as_str(), "strat_x" | "strat_y" | "block")
                || p.models.iter().any(|s| s == "MAXENT"))
    {
        return Err("当前计算需要完整的经纬度列".into());
    }
    let predictors = table::columns(&p.table_columns, &headers)?;
    let sp = column(&["species", "scientificname", "物种"])?.ok_or("缺少 species")?;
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
    let mut species = String::new();
    for (idx, r) in table.records().enumerate() {
        let r = r?;
        let line = idx + 2;
        if idx >= 150000 {
            return Err("记录过多，单次最多 150000 行".into());
        }
        if r[sp].is_empty() || !species.is_empty() && species != r[sp] {
            return Err(format!("第 {line} 行物种名缺失或不一致").into());
        }
        if species.is_empty() {
            species = r[sp].to_string()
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
                _ => {
                    return Err(format!("第 {line} 行需要 TRUE、FALSE、1 或 0 作为训练掩码").into())
                }
            }
        } else if p.cv == "user" {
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
        if let Some(old) = seen.get(&id) {
            if !p.deduplicate || old.y != y || old.fold != fold || old.weight != weight {
                return Err(format!("第 {line} 行与已有记录同像元或标签冲突").into());
            }
            dropped.push((line, "duplicate"));
            continue;
        }
        seen.insert(
            id,
            Record {
                id,
                source: Some(line),
                x: table::read(&r, &predictors)?,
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
) -> Result<Vec<Record>> {
    let g = &data.grid;
    let mut input = input(p, Some(g), dropped)?;
    if input.keys().any(|id| reserved.contains(id)) {
        return Err("SDMFLOW_EVALUATION_OVERLAP: 训练与独立评估存在相同像元".into());
    }
    let mut mask = if let Some(path) = &p.mask {
        let mut m = Layer::open(path)?;
        m.align(g, &p.alignment, true)?;
        Some(m)
    } else {
        None
    };
    for r in input.values_mut() {
        let (col, row) = ((r.id % g.width) as usize, r.id / g.width);
        if let Some(m) = mask.as_mut() {
            if !(m.row(row)?[col] > 0.) {
                return Err(format!("第 {} 行不在掩膜内", r.source.unwrap_or(0)).into());
            }
        }
        for layer in &mut data.layers {
            let v = layer.row(row)?[col];
            if !v.is_finite() {
                return Err(format!("第 {} 行位于 NoData 像元", r.source.unwrap_or(0)).into());
            }
            r.x.push(v);
        }
    }
    let mut rows = Vec::<Record>::new();
    for item in input.values() {
        if p.thin_km > 0.
            && rows
                .iter()
                .any(|v| v.y == item.y && great_circle(item.lon, item.lat, v) < p.thin_km)
        {
            dropped.push((item.source.unwrap_or(0), "distance"));
            continue;
        }
        rows.push(item.clone());
    }
    if p.response == "presence" && p.pseudo_absence != "user" {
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
            let unavailable = input
                .keys()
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
            if reserved.contains(&id) || input.contains_key(&id) || x.iter().any(|v| !v.is_finite())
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
                for r in &rows {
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
    let k = assign_folds(p, names, rows)?;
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
    let stratified = p.binary() || p.factor();
    let groups = if p.binary() {
        2
    } else if p.factor() {
        1 + rows.iter().map(|r| r.y as usize).max().unwrap_or(0)
    } else {
        1
    };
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
fn train(p: &Project, names: &[String], rows: &[Record], holdout: usize) -> Result<TrainingData> {
    let part = rows
        .iter()
        .filter(|r| holdout == 0 || r.fold != holdout)
        .collect::<Vec<_>>();
    let n = part.len() as f64;
    let positives = part.iter().map(|r| r.y).sum::<f64>();
    let class_weights = p
        .prevalence
        .map(|v| {
            sdmflow_engine::calibration::prevalence_weights(
                positives as usize,
                (n - positives) as usize,
                v,
            )
        })
        .transpose()?;
    Ok(TrainingData {
        features: part.iter().map(|r| r.x.clone()).collect(),
        labels: part.iter().map(|r| r.y).collect(),
        weights: Some(
            part.iter()
                .map(|r| {
                    if let Some((yes, no)) = class_weights {
                        if r.y == 1. {
                            yes
                        } else {
                            no
                        }
                    } else if p.weights == "balanced" {
                        0.5 * n / if r.y == 1. { positives } else { n - positives }
                    } else {
                        r.weight
                    }
                })
                .collect(),
        ),
        variable_names: names.to_vec(),
        fold_ids: None,
    })
}

#[derive(Serialize, Deserialize)]
struct Bundle {
    version: usize,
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
    bundle: Bundle,
    report: serde_json::Value,
    oof: Vec<Vec<f64>>,
    full: Vec<Vec<f64>>,
    metrics: evaluation::Measures,
    members: Vec<archive::Member>,
}
#[allow(clippy::too_many_arguments)]
fn build(
    stage: &Path,
    external: &[Record],
    p: &Project,
    rows: &[Record],
    features: &[String],
    k: usize,
    progress: &Progress,
    cache: &Cache,
) -> Result<Trained> {
    let ys = rows.iter().map(|r| r.y).collect::<Vec<_>>();
    let classes = if p.factor() {
        ys.iter().copied().fold(0., f64::max) as usize + 1
    } else {
        2
    };
    let mut members = Vec::new();
    let mut report = serde_json::Map::new();
    let mut cutoffs = vec![];
    let mut oof_cuts: Vec<Vec<f64>> = vec![];
    let mut oof = vec![];
    let mut full = vec![];
    let (mut fits, mut weights, mut selected) = (vec![], vec![], vec![]);
    for (id, algo) in p.models.iter().enumerate() {
        let effective = p.options_for(algo);
        let p = &effective;
        let mut tuning = Vec::new();
        let learner = |fold: usize| -> Result<archive::Fold> {
            if let Some(record) = cache.read_fit(algo, fold) {
                if fold != 0 {
                    progress.reused.fetch_add(1, Ordering::Relaxed);
                } else {
                    progress.reused_full.fetch_add(1, Ordering::Relaxed);
                }
                return Ok(record);
            }
            let mut tuning_record = None;
            let chosen;
            let p = if p.tune {
                let (params, record) = calibrate(p, algo, features, rows, fold, progress, cache)?;
                chosen = params;
                tuning_record = Some(record);
                &chosen
            } else {
                p
            };
            let data = train(p, features, rows, fold)?;
            let model: Result<Fitted> = if algo == "MAXENT" {
                if p.weights == "user" {
                    return Err("MAXENT 不支持用户指定样本权重".into());
                }
                let coords = rows
                    .iter()
                    .filter(|r| fold == 0 || r.fold != fold)
                    .map(|r| (r.lon, r.lat))
                    .collect::<Vec<_>>();
                crate::maxent_runner::train(&data, &coords, &cache.path, progress, &p.parameters)
            } else {
                Ok(sdmflow_engine::design::fit(
                    algo,
                    &data,
                    &p.response,
                    p.ridge,
                    p.sre_quantile,
                    &p.tree,
                    if algo == "CTA"
                        || (matches!(algo.as_str(), "RF" | "RFd") && p.tree.rf_reference)
                    {
                        p.seed
                    } else {
                        p.seed.wrapping_add(fold as u64)
                    },
                    &p.formula,
                    p.interactions,
                    &p.categorical,
                    &p.parameters,
                )?)
            };
            let record = archive::Fold {
                model: p.postfit(algo, model?, &data)?,
                tuning: tuning_record,
            };
            progress.check()?;
            cache.store_fit(algo, fold, &record)?;
            Ok(record)
        };
        let mut held = vec![f64::NAN; rows.len()];
        let mut validation = vec![];
        let mut held_cuts = vec![p.cutoff; rows.len()];
        for fold in 1..=k {
            progress.step(format!("{algo} 交叉验证  {fold} / {k}"))?;
            let checkpoint = learner(fold)?;
            let values = rows
                .iter()
                .map(|r| checkpoint.model.predict(&r.x))
                .collect::<Vec<_>>();
            let (member, details, threshold) = archive::retain(
                p,
                stage,
                algo,
                fold,
                0,
                features,
                classes,
                rows,
                external,
                &checkpoint.model,
                &values,
                checkpoint.tuning.as_ref(),
            )?;
            for (i, _) in rows.iter().enumerate().filter(|(_, r)| r.fold == fold) {
                held_cuts[i] = threshold;
                held[i] = values[i];
            }
            if let Some(selected) = checkpoint.tuning {
                tuning.push(selected);
            }
            members.push(member);
            validation.push(details);
        }
        let test_y = rows
            .iter()
            .filter(|r| r.fold > 0)
            .map(|r| r.y)
            .collect::<Vec<_>>();
        let test_scores = held
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .collect::<Vec<_>>();
        let pooled = p.measure(&test_y, &test_scores, classes)?;
        let measure = pooled["raw"][p.keys().0].as_f64().ok_or("评估分数无效")?;
        let auc = if p.binary() || p.factor() {
            measure
        } else {
            1. / (measure + 1e-12)
        };
        if p.min_auc.is_none_or(|threshold| auc >= threshold) {
            selected.push(id);
            weights.push(auc)
        }
        progress.step(format!("{algo} 全数据拟合"))?;
        let checkpoint = learner(0)?;
        let fit = checkpoint.model;
        let pred = rows.iter().map(|r| fit.predict(&r.x)).collect::<Vec<_>>();
        let (member, details, threshold) = archive::retain(
            p,
            stage,
            algo,
            0,
            id,
            features,
            classes,
            rows,
            external,
            &fit,
            &pred,
            checkpoint.tuning.as_ref(),
        )?;
        if let Some(selected) = checkpoint.tuning {
            tuning.push(selected);
        }
        members.push(member);
        cutoffs.push(threshold);
        oof_cuts.push(held_cuts);
        let calibration = &details["calibration"];
        report.insert(
            algo.clone(),
            json!({"class_weights":details["class_weights"],"base_settings":settings::snapshot(p,algo),"effective_settings":details["effective_settings"],"dnn_training":details["dnn_training"],"forest":details["forest"],"gbm_selection":details["gbm_selection"],"scaling":details["scaling"],"tuning":tuning,"folds":validation,"out_of_fold":pooled,"calibration":calibration,"evaluation":details["evaluation"],"selection":details["selection"],"training_optima":details["training_optima"]}),
        );
        fits.push(fit);
        oof.push(held);
        full.push(pred);
    }
    if selected.is_empty() {
        return Err("SDMFLOW_NO_SELECTED_MODELS".into());
    }
    if weights.iter().sum::<f64>() == 0. {
        if p.ensemble == "EMwmean" {
            return Err("SDMFLOW_ZERO_ENSEMBLE_WEIGHT".into());
        }
        weights.fill(1.);
    }

    let mut ensemble_oof = vec![];
    for i in 0..rows.len() {
        if rows[i].fold == 0 {
            ensemble_oof.push(f64::NAN);
            continue;
        }
        let vals = selected.iter().map(|&j| oof[j][i]).collect::<Vec<_>>();
        let cuts = selected.iter().map(|&j| oof_cuts[j][i]).collect::<Vec<_>>();
        ensemble_oof.push(p.aggregate(&vals, &weights, &cuts)?);
    }
    let test_y = rows
        .iter()
        .filter(|r| r.fold > 0)
        .map(|r| r.y)
        .collect::<Vec<_>>();
    let tested = ensemble_oof
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .collect::<Vec<_>>();
    let scores = p.measure(&test_y, &tested, classes)?;
    let metrics: evaluation::Measures = serde_json::from_value(scores["raw"].clone())?;
    report.insert("ensemble".into(),json!({"method":p.ensemble,"descriptive_pooled_scores":scores,"selection_uses_oof":p.min_auc.is_some()||p.ensemble=="EMwmean","included":selected.iter().map(|&i|p.models[i].as_str()).collect::<Vec<_>>()}));
    oof.push(ensemble_oof);
    let ranges = (0..features.len())
        .map(|j| {
            rows.iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), r| {
                    (a.min(r.x[j]), b.max(r.x[j]))
                })
        })
        .collect();
    Ok(Trained {
        members,
        bundle: Bundle {
            version: 1,
            variables: features.to_vec(),
            names: p.models.clone(),
            fits,
            selected,
            reference: None,
            cutoffs,
            weights,
            ranges,
        },
        report: serde_json::Value::Object(report),
        oof,
        full,
        metrics,
    })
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
    let mut stack = Data::open(paths, p)?;
    if stack.names != model.variables {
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
        .filter(|d| (ordinal || p.binary()) && d.join(baseline_file).is_file())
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
    let mem = g.width as u64 * g.height as u64 * products.len() as u64 * 4;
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
        if keep && x.iter().all(|v| v.is_finite()) {
            valid += 1;
            scores.clear();
            kept.clear();
            for fit in &model.fits {
                scores.push(fit.predict(x))
            }
            for &i in &model.selected {
                kept.push(scores[i])
            }

            let clamped = x
                .iter()
                .zip(&model.ranges)
                .filter(|(v, (a, b))| *v < a || *v > b)
                .count() as f64;
            let probability = if p.factor() {
                let (cls, frequency) =
                    ensemble::vote(&kept.iter().map(|v| *v as usize).collect::<Vec<_>>())?;
                scores.extend([cls as f64, frequency, cls as f64, clamped]);
                cls as f64
            } else {
                let mut e = ensemble::statistics(&kept, &model.weights, &cuts, ci)?;
                if let Some(reference) = &model.reference {
                    e.weighted = if reference.is_empty() {
                        -9999.
                    } else {
                        reference.iter().zip(&kept).map(|(w, v)| w * v).sum()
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
                    if model.names.len() <= 24 {
                        for i in 0..model.names.len() {
                            let t = model.cutoffs.get(i).copied().unwrap_or(p.cutoff);
                            let score = scores[i];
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
            for (i, &s) in scores.iter().enumerate() {
                if !(s as f32).is_finite() {
                    return Err("SDMFLOW_NONFINITE_PROJECTION".into());
                }
                rows[i][col] = s as f32
            }
            if y % stride == 0 && col % stride as usize == 0 {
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
        }
        if col + 1 == g.width as usize {
            for (img, row) in imgs.iter_mut().zip(rows.iter_mut()) {
                img.write_strip(row)?;
                row.fill(-9999.)
            }
        }
        Ok(())
    })?;
    if valid == 0 {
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
        let mut stats = json!(change.report());
        stats["km2"] = json!({"loss":areas[0],"stable_presence":areas[1],"stable_absence":areas[2],"gain":areas[3],"sphere_radius_km":6371.0088});
        fs::write(out.join("range.json"), serde_json::to_vec_pretty(&stats)?)?;
    }
    fs::write(
        out.join("layers.json"),
        serde_json::to_vec_pretty(
            &json!({"outputs":products,"valid_pixels":valid,"input_layers":paths,"extent":[g.x,g.y-g.height as f64*g.dy,g.x+g.width as f64*g.dx,g.y],"grid_template":p.template,"output_epsg":4326,"input_epsg":stack.layers.iter().map(|l|l.projection.as_ref().map_or(4326,|c|c.epsg)).collect::<Vec<_>>(),
        "range_comparison":if compare{"aligned"}else if now.is_some(){"different_grid"}else{"baseline"}}),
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
    p.validate()?;
    progress.step("核对输入与文件摘要")?;
    if out.try_exists()? {
        return Err("结果目录已存在，请选择新位置".into());
    }
    let mut job = p.clone();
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
    rows: Vec<Record>,
    external: Vec<Record>,
    names: Vec<String>,
    n_pres: usize,
    dropped: Vec<(usize, &'static str)>,
    k: usize,
    protected: Vec<u32>,
}
fn collect_samples(p: &Project, progress: &Progress) -> Result<PreparedData> {
    progress.step("提取环境变量与采样")?;
    let mut data = if p.layers.is_empty() {
        None
    } else {
        Some(Data::open(&p.layers, p)?)
    };
    let mut dropped = Vec::new();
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
        ev.deduplicate = false;
        ev.cv = "kfold".into();
        ev.weights = "uniform".into();
        if let Some(d) = data.as_mut() {
            sample(&ev, d, &mut vec![], progress, &HashSet::new())?
        } else {
            table::observations(&ev, &mut vec![], progress)?
        }
    } else {
        Vec::new()
    };
    let occupied = external.iter().map(|r| r.id).collect::<HashSet<_>>();
    let mut rows = if let Some(d) = data.as_mut() {
        sample(p, d, &mut dropped, progress, &occupied)?
    } else {
        let rows = table::observations(p, &mut dropped, progress)?;
        if !external.is_empty() {
            let key = |r: &Record| {
                if r.lon.is_finite() {
                    vec![r.lon.to_bits(), r.lat.to_bits()]
                } else {
                    r.x.iter().map(|x| x.to_bits()).collect()
                }
            };
            let candidates = external.iter().map(key).collect::<HashSet<_>>();
            if rows.iter().any(|r| candidates.contains(&key(r))) {
                return Err("SDMFLOW_EVALUATION_OVERLAP".into());
            }
        }
        rows
    };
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
    let n_pres = if p.binary() {
        rows.iter().filter(|r| r.y == 1.).count()
    } else {
        0
    };
    let names = data.as_ref().map_or(&p.table_columns, |d| &d.names);
    let k = assign_folds(p, names, &mut rows)?;
    let names = names.clone();
    let protected = background::protect_levels(p, &names, &mut rows)?;
    drop(data);
    Ok(PreparedData {
        rows,
        external,
        names,
        n_pres,
        dropped,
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
        rows,
        external,
        names,
        n_pres,
        dropped,
        k,
        protected,
    } = collect_samples(p, progress)?;
    validation_check(p, &rows, k)?;
    background::check_levels(p, &names, &rows, &external)?;
    let transaction = tempfile::Builder::new()
        .prefix(".partial-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let stage = transaction.path().to_path_buf();
    let mut trained = build(&stage, &external, p, &rows, &names, k, progress, &cache)?;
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
    prepare::masks(&stage.join("calibration.csv"), p, &rows, k)?;
    background::write_rows(&stage, &rows, p, &protected)?;
    groups::independent(p, &stage, &external, &rows, &trained.bundle)?;
    analysis(p, &stage, &rows, &trained, progress)?;
    let current = stage.join("current");
    let preview = project(p, &trained.bundle, &p.layers, &current, None, progress)?;
    for (key, scenario) in &p.scenarios {
        project(
            p,
            &trained.bundle,
            scenario,
            &stage.join(key),
            Some(&current),
            progress,
        )?;
    }
    progress.step("生成模型诊断与图表")?;
    diagnostics::write_rows(&stage, &rows, &trained, p)?;
    let odmap = diagnostics::protocol(&stage, p, &trained, &species, &rows, external.len())?;
    figures::write_all(p, &stage, &rows, &trained, &odmap)?;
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
            &json!({"summary_sha256":outputs,"species":species,"catalog_sha256":checksum(&stage.join("catalog.json"))?,"model_sha256":model_sha,"project_sha256":project_sha,"reused_folds":progress.reused.load(Ordering::Relaxed),"reused_full":progress.reused_full.load(Ordering::Relaxed),"input_sha256":hashes,"excluded":dropped,"n_observations":rows.len(),"n_presences":p.binary().then_some(n_pres),
        "n_negative":p.binary().then_some(rows.len()-n_pres),"training_only_for_levels":protected,"aggregation":p.aggregation,"reference_sampling":p.reference_sampling,"requested_background":if p.response=="presence"{Some(p.background)}else{None},"folds":k,"status":"complete"}),
        )?,
    )?;
    if cache_location == out && p.wants_blends() {
        blends::generate(p, &stage, &stage, &[], progress)?;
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

fn sources(p: &Project) -> Result<BTreeMap<PathBuf, String>> {
    let mut map = BTreeMap::new();
    for path in std::iter::once(&p.observations)
        .chain(p.layers.iter())
        .chain(p.priority_masks.iter())
        .chain(p.mask.iter())
        .chain(p.template.iter())
        .chain(p.evaluation.iter())
        .chain(p.scenarios.values().flatten())
    {
        map.insert(path.clone(), checksum(path)?);
    }
    Ok(map)
}

struct Cache {
    path: PathBuf,
    key: String,
}
const CACHE_INPUTS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/cache_inputs.rs"));
impl Cache {
    fn new(out: &Path, p: &Project, hashes: &BTreeMap<PathBuf, String>) -> Result<Self> {
        let mut digest = Sha256::new();
        digest.update(serde_json::to_vec(&(p, hashes))?);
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
    let mut rng = p.seed;
    let mut imp = csv::Writer::from_path(stage.join("importance.csv"))?;
    imp.write_record(["model", "variable", "replicate", "one_minus_correlation"])?;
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
        figures::surfaces(stage, model, &means, &levels, progress, p.surface_points)?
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
        for (j, var) in model.variables.iter().enumerate() {
            progress.step(format!(
                "{name} 变量分析  {} / {}",
                j + 1,
                model.variables.len()
            ))?;
            let mut ids = (0..samples.len()).collect::<Vec<_>>();
            for r in 0..p.importance_reps {
                for i in (1..ids.len()).rev() {
                    ids.swap(i, random(&mut rng) as usize % (i + 1))
                }
                let mut x = means.clone();
                let v = samples
                    .iter()
                    .zip(&ids)
                    .map(|(row, &i)| {
                        x.clone_from(&row.x);
                        x[j] = samples[i].x[j];
                        fit.predict(&x)
                    })
                    .collect::<Vec<_>>();
                let importance = evaluation::correlation(&trained.full[idx], &v).map(|c| 1. - c);
                imp.serialize((name, var, r + 1, importance))?;
            }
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
    imp.flush()?;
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
    fs::write(stage.join("report.md"), report)?;
    Ok(())
}

fn calibrate(
    p: &Project,
    algo: &str,
    features: &[String],
    rows: &[Record],
    excluded: usize,
    progress: &Progress,
    cache: &Cache,
) -> Result<(Project, serde_json::Value)> {
    let defaults = match algo {
        "GLM" => vec![0.01, 0.1, 1., 10.],
        "SRE" => vec![0., 0.025, 0.05, 0.1],
        "CTA" => vec![0.001, 0.01, 0.05],
        "GBM" => vec![1., 2., 4.],
        "RF" | "RFd" | "XGBOOST" => vec![3., 6., 10.],
        "GAM" => vec![0.1, 1., 10.],
        "MARS" | "FDA" => vec![0.5, 1.5, 3.],
        "MAXENT" | "MAXNET" => vec![0.5, 1., 2.],
        "ANN" => vec![2., 6., 12.],
        "DNN" => vec![8., 16., 32.],
        _ => return Err("未知调参算法".into()),
    };
    let values = p.grid.get(algo).cloned().unwrap_or(defaults);
    let mut inner = rows
        .iter()
        .filter(|r| excluded == 0 || r.fold != excluded)
        .cloned()
        .collect::<Vec<_>>();
    let mut cfg = p.clone();
    let groups = if p.factor() || p.binary() {
        1 + inner.iter().map(|r| r.y as usize).max().unwrap_or(0)
    } else {
        1
    };
    let smallest = (0..groups)
        .map(|i| {
            inner
                .iter()
                .filter(|r| groups == 1 || r.y as usize == i)
                .count()
        })
        .min()
        .unwrap_or(0);
    if smallest < 2 {
        return Err("无法在训练折内形成至少两组样本，请关闭调参或补充数据".into());
    }
    cfg.folds = 3.min(smallest);
    cfg.cv = "kfold".into();
    cfg.seed = p.seed.wrapping_add(31 * excluded as u64).max(1);
    let k = folds(&cfg, features, &mut inner)?;
    let mut candidates = Vec::new();
    let mut best = None;
    let mut quality = f64::NEG_INFINITY;
    for value in values {
        progress.step(format!("内层调参 {algo}  外折 {excluded}  参数值 {value}"))?;
        let mut candidate = cfg.clone();
        if matches!(algo, "GBM" | "RF" | "RFd" | "XGBOOST" | "ANN" | "DNN") && value.fract() != 0. {
            return Err("候选数值需要整数".into());
        }
        match algo {
            "GAM" => candidate.parameters.smoothing = value,
            "MARS" => candidate.parameters.mars_penalty = value,
            "FDA" => candidate.parameters.fda_penalty = value,
            "MAXENT" => candidate.parameters.maxent_penalty = value,
            "MAXNET" => candidate.parameters.maxnet_penalty = value,
            "ANN" => candidate.parameters.ann_units = value as usize,
            "DNN" => {
                candidate.parameters.dnn_layers =
                    vec![value as usize, ((value as usize) / 2).max(1)]
            }
            "GLM" => candidate.ridge = value,
            "SRE" => candidate.sre_quantile = value,
            "CTA" => candidate.tree.cta_cp = value,
            "GBM" => candidate.tree.gbm_depth = value as usize,
            "RF" | "RFd" if candidate.tree.rf_reference => {
                candidate.tree.rf_depth_limit = Some(value as usize);
                candidate.tree.depth = value as usize;
            }
            _ => candidate.tree.depth = value as usize,
        }
        candidate.parameters.validate()?;
        let mut held = vec![0.; inner.len()];
        let mut failure = None;
        for fold in 1..=k {
            progress.check()?;
            let training = train(&candidate, features, &inner, fold)?;
            let model = if algo == "MAXENT" {
                let xy = inner
                    .iter()
                    .filter(|r| r.fold != fold)
                    .map(|r| (r.lon, r.lat))
                    .collect::<Vec<_>>();
                crate::maxent_runner::train(
                    &training,
                    &xy,
                    &cache.path,
                    progress,
                    &candidate.parameters,
                )
                .map_err(|e| e.to_string())
            } else {
                sdmflow_engine::design::fit(
                    algo,
                    &training,
                    &candidate.response,
                    candidate.ridge,
                    candidate.sre_quantile,
                    &candidate.tree,
                    if matches!(algo, "RF" | "RFd") && candidate.tree.rf_reference {
                        cfg.seed
                    } else {
                        cfg.seed.wrapping_add(fold as u64)
                    },
                    &candidate.formula,
                    candidate.interactions,
                    &candidate.categorical,
                    &candidate.parameters,
                )
            };
            match model.and_then(|fit| candidate.postfit(algo, fit, &training)) {
                Ok(model) => {
                    for (i, r) in inner.iter().enumerate().filter(|(_, r)| r.fold == fold) {
                        held[i] = model.predict(&r.x);
                    }
                }
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            }
        }
        if let Some(error) = failure {
            candidates.push(json!({"value":value,"error":error}));
            continue;
        }
        let actual = inner.iter().map(|v| v.y).collect::<Vec<_>>();
        let key = p.tuning_metric.as_deref().unwrap_or(p.keys().0);
        let score = p.measure(&actual, &held, groups)?["raw"][key]
            .as_f64()
            .ok_or("调参指标缺失")?;
        candidates.push(json!({"value":value,"score":score}));
        let utility = match key {
            "RMSE" | "MSE" | "MAE" | "Max_error" | "FAR" | "POFD" => -score,
            "BIAS" => -(score - 1.).abs(),
            _ => score,
        };
        if utility > quality + 1e-12 {
            best = Some((value, candidate));
            quality = utility;
        }
    }
    let (chosen, mut config) = best.ok_or("内层候选模型全部失败")?;
    config.seed = p.seed;
    let applied = settings::snapshot(&config, algo);
    Ok((
        config,
        json!({"holdout":excluded,"n_train":inner.len(),"folds":k,"metric":p.tuning_metric.as_deref().unwrap_or(p.keys().0),"candidates":candidates,"chosen":chosen,"effective_settings":applied}),
    ))
}

fn replicate(p: &Project, pa: usize, cv: usize) -> Project {
    let mut job = p.clone();
    job.cv_repetitions = 1;
    job.cv_column = cv + 1;
    job.pa_column = pa + 1;
    if !job.models_pa.is_empty() {
        job.models.retain(|algo| {
            p.models_pa
                .get(algo)
                .is_none_or(|assigned| assigned.contains(&(pa + 1)))
        });
        job.models_pa.clear();
        job.grid.retain(|algo, _| job.models.contains(algo));
    }
    if p.response == "presence" && (p.reference_sampling || !p.background_sizes.is_empty()) {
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
    fs::write(stage.join("report.md"),format!("# 重复任务\n\n已运行 {} 个伪缺失样本集，每组 {} 次交叉验证。每次任务目录均保存独立结果。summary.csv 是逐次评分，窗口显示跨任务平均指标和最后一次的栅格缩略图。\n",p.pa_repetitions,p.cv_repetitions))?;
    progress.check()?;
    archive::seal(&stage, "batch-audit.json", progress)?;
    progress.check()?;
    fs::rename(stage, out)?;
    Ok(s)
}

pub fn forecast(
    previous: &Path,
    layers: &[PathBuf],
    out: &Path,
    progress: &Progress,
) -> Result<Summary> {
    progress.step("检查已保存的模型和变量顺序")?;
    if out.try_exists()? {
        return Err("输出文件夹已存在".into());
    }
    let audit_file = previous.join("audit.json");
    let model_file = previous.join("models.json");
    let project_file = previous.join("project.json");
    if fs::metadata(&audit_file)?.len() > 64 * 1024 * 1024
        || fs::metadata(&model_file)?.len() > 512 * 1024 * 1024
    {
        return Err("模型文件过大".into());
    }
    let audit: serde_json::Value = serde_json::from_slice(&fs::read(audit_file)?)?;
    if audit["status"] != "complete"
        || audit["model_sha256"] != checksum(&model_file)?
        || audit["project_sha256"] != checksum(&project_file)?
    {
        return Err("SDMFLOW_CHECKSUM: 模型或工程文件发生改变".into());
    }
    let mut p = Project::load(&project_file)?;
    let model: Bundle = serde_json::from_slice(&fs::read(model_file)?)?;
    if model.version != 1
        || (!model.cutoffs.is_empty() && model.cutoffs.len() != model.names.len())
        || !blends::valid_names(&p, &model, &audit)
        || model.names.len() != model.fits.len()
        || model.variables.len() != model.ranges.len()
        || model.selected.is_empty()
        || model.selected.len() != model.weights.len()
        || model.selected.iter().any(|&i| i >= model.fits.len())
    {
        return Err("SDMFLOW_MODEL_FORMAT".into());
    }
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
    p.mask = None;
    if table::csv(&sorted) {
        p.template = None;
    }
    let template_sha = p.template.as_deref().map(checksum).transpose()?;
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
        if base.join("binary.tif").is_file() || base.join("prediction.tif").is_file() {
            Some(base.as_path())
        } else {
            None
        },
        progress,
    )?;
    if template_sha != p.template.as_deref().map(checksum).transpose()?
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
            &json!({"layers":sorted,"sha256":digests,"template":p.template,"template_sha256":template_sha,"trained_model":audit["model_sha256"],"status":"complete"}),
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
    progress.step("核对已保存的模型目录和项目参数")?;
    if out.try_exists()? || layers.is_empty() {
        return Err("需要新的输出目录和预测变量".into());
    }
    let mut original = Project::load(&previous.join("project.json"))?;
    original.ensemble = p.ensemble.clone();
    original.member_source = p.member_source.clone();
    original.em_by = p.em_by.clone();
    original.selection_metric = p.selection_metric.clone();
    original.selection_dataset = p.selection_dataset.clone();
    original.chosen_members = p.chosen_members.clone();
    original.user_scores = p.user_scores.clone();
    original.score_threshold = p.score_threshold;
    original.weight_decay = p.weight_decay;
    original.alpha = p.alpha;
    original.cutoff = p.cutoff;
    original.alignment = p.alignment.clone();
    original.priority_masks.clear();
    original.mask = None;
    original.template = if table::csv(layers) {
        None
    } else {
        p.template.clone()
    };
    original.scenarios.clear();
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
    let temp = tempfile::Builder::new()
        .prefix(".partial-ensemble-")
        .tempdir_in(out.parent().ok_or("无效路径")?)?;
    let template_sha = original.template.as_deref().map(checksum).transpose()?;
    let inputs = layers
        .iter()
        .map(|p| checksum(p))
        .collect::<Result<Vec<_>>>()?;
    blends::generate(&original, previous, temp.path(), &index, progress)?;
    if template_sha != original.template.as_deref().map(checksum).transpose()?
        || inputs
            != layers
                .iter()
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
    archive::seal(temp.path(), "assembly.json", progress)?;
    progress.check()?;
    fs::rename(temp.path(), out)?;
    Ok(())
}

#[cfg(test)]
mod cache_coverage {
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
                std::fs::read(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("..")
                        .join(suffix)
                )
                .unwrap()
            );
        }
    }
}
