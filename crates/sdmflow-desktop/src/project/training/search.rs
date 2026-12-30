//! A budget applies to one algorithm in one outer fit, including full refits.
use super::*;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub axes: BTreeMap<String, Vec<Value>>,
    pub budget: usize,
    pub folds: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<sdmflow_engine::model_choice::Policy>,
}

impl Search {
    pub fn combinations(&self) -> usize {
        self.axes
            .values()
            .fold(1usize, |n, a| n.saturating_mul(a.len()))
    }

    // Decode one mixed-radix index without allocating the Cartesian product.
    fn point(&self, mut index: usize) -> Value {
        let mut point = serde_json::Map::new();
        for (key, axis) in self.axes.iter().rev() {
            point.insert(key.clone(), axis[index % axis.len()].clone());
            index /= axis.len();
        }
        Value::Object(point)
    }

    pub(super) fn choices(&self, mut seed: u64) -> Vec<Value> {
        let count = self.combinations();
        if count <= self.budget {
            return (0..count).map(|i| self.point(i)).collect();
        }
        // Floyd's sample without replacement. Keep a stable tie order across workers.
        let mut selected = BTreeSet::new();
        for last in count - self.budget..count {
            let at = (random(&mut seed) as usize) % (last + 1);
            if !selected.insert(at) {
                selected.insert(last);
            }
        }
        selected.into_iter().map(|i| self.point(i)).collect()
    }
}

pub(in crate::project) fn validate_search(p: &Project) -> Result<()> {
    if p.models.iter().any(|algo| algo == "MAXNET") {
        p.parameters
            .check_maxnet_predictors(p.layers.len() + p.table_columns.len())?;
    }
    if matches!(p.cv.as_str(), "group" | "grid") {
        check_backend_splits(p)?;
    }
    for (algo, space) in &p.search {
        if !p.models.contains(algo)
            || p.grid.contains_key(algo)
            || !(1..=8).contains(&space.axes.len())
            || !(1..=64).contains(&space.budget)
            || !(2..=10).contains(&space.folds)
            || space.combinations() == usize::MAX
        {
            return Err(format!("SDMFLOW_TUNING_SEARCH: {algo} 需已选择，含 1–8 个参数、1–64 次试验、2–10 折，且不与旧网格重复").into());
        }
        if let Some(rule) = &space.selection {
            validate_policy(p, algo, rule)?;
        }
        let mut trial = p.options_for(algo);
        if p.tune && !trial.tune {
            return Err(format!("SDMFLOW_TUNING_SEARCH: {algo} 固定预设不能联合调参").into());
        }
        if algo == "GLM" && trial.formula == "s_smoother" && !space.axes.contains_key("formula") {
            return Err("SDMFLOW_TUNING_SEARCH: GLM 样条公式不使用岭惩罚，请选择其他公式".into());
        }
        for (name, axis) in &space.axes {
            validate_axis(&mut trial, algo, name, axis)?;
        }
    }
    Ok(())
}

// These estimators can perform a third split internally. Their native split
// protocols currently accept row indices, not site or grid identities.
fn check_backend_splits(p: &Project) -> Result<()> {
    for algo in &p.models {
        let option = match algo.as_str() {
            "CTA" if p.options_for(algo).tree.cta_xval > 0 => "cta_xval",
            "GBM" if p.options_for(algo).tree.gbm_cv_folds > 0 => "gbm_cv_folds",
            _ => continue,
        };
        return Err(format!(
            "SDMFLOW_TUNING_UNGROUPED_CV: {algo} 内置交叉验证按记录划分，无法保留分组。请将 tree.{option} 设为 0，关闭会覆盖该值的预设，并按分组内折调参"
        ).into());
    }
    Ok(())
}

fn validate_policy(
    p: &Project,
    algo: &str,
    rule: &sdmflow_engine::model_choice::Policy,
) -> Result<()> {
    rule.validate()?;
    if algo != "MAXNET" || !p.tune || !p.binary() {
        return Err("SDMFLOW_CHOICE_BACKEND: 仅支持启用调参的原生 MAXNET 二元模型".into());
    }
    if p.tuning_metric.is_some() && p.tuning_metric.as_deref() != Some("AUCroc") {
        return Err(
            "SDMFLOW_CHOICE_METRIC: 选模排序使用折均 AUC 及遗漏率，请清空其他调参指标".into(),
        );
    }
    if rule.aicc_domain.is_some()
        && (p.response != "presence"
            || !matches!(p.pseudo_absence.as_str(), "random" | "user")
            || p.weights == "user"
            || p.scale_models
            || p.bias_layer.is_some()
            || !p.priority_masks.is_empty()
            || !p.factor_priority.is_empty())
    {
        return Err("SDMFLOW_CHOICE_DOMAIN: AICc 只适用于明确声明有代表性的等权训练背景，不能使用实测缺失、定向抽样、用户权重或预测校准".into());
    }
    Ok(())
}

fn validate_axis(trial: &mut Project, algo: &str, name: &str, axis: &[Value]) -> Result<()> {
    if !(1..=64).contains(&axis.len()) {
        return Err(format!("SDMFLOW_TUNING_AXIS: {algo}.{name} 需 1–64 个候选").into());
    }
    for (index, value) in axis.iter().enumerate() {
        apply(trial, algo, name, value)?;
        let repeated = axis[..index]
            .iter()
            .any(|old| value == old || (value.is_number() && value.as_f64() == old.as_f64()));
        if repeated {
            return Err(format!("SDMFLOW_TUNING_AXIS: {algo}.{name} 候选重复").into());
        }
    }
    Ok(())
}

fn apply(cfg: &mut Project, algo: &str, name: &str, value: &Value) -> Result<()> {
    let invalid = || format!("SDMFLOW_TUNING_AXIS: {algo}.{name} = {value}");
    let whole = |min: usize, max: usize| {
        value
            .as_f64()
            .filter(|n| n.fract() == 0. && *n >= min as f64 && *n <= max as f64)
            .map(|n| n as usize)
            .ok_or_else(invalid)
    };
    let real = |min: f64, max: f64| {
        value
            .as_f64()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(invalid)
    };
    if algo == "ANN"
        && cfg.parameters.ann_optimizer == "nnet"
        && matches!(name, "learning_rate" | "batch")
    {
        return Err("SDMFLOW_TUNING_AXIS: ANN 的 nnet 求解器不使用学习率和小批次大小".into());
    }
    let predictors = cfg.layers.len() + cfg.table_columns.len();
    if (algo, name) == ("GLM", "formula") && predictors == cfg.categorical.len() {
        return Err("SDMFLOW_TUNING_AXIS: 全部为分类变量，formula 不改变数值基函数".into());
    }
    if algo == "MAXNET" && cfg.parameters.maxnet_solver == "glmnet" && name == "maxnet_iterations" {
        return Err(
            "SDMFLOW_TUNING_AXIS: maxnet 参考路径使用固定的坐标扫描预算，不能搜索原生迭代上限"
                .into(),
        );
    }
    let tree = &mut cfg.tree;
    let opt = &mut cfg.parameters;
    match (algo, name) {
        ("GLM", "ridge") => cfg.ridge = real(0., f64::MAX)?,
        ("GLM", "formula") => {
            cfg.formula = value
                .as_str()
                .filter(|f| matches!(*f, "simple" | "quadratic" | "polynomial"))
                .ok_or_else(invalid)?
                .into()
        }
        ("GLM", "interactions") => {
            cfg.interactions = whole(0, predictors.saturating_sub(1).min(2))?
        }
        ("CTA", "cta_cp") => tree.cta_cp = real(0., 1.)?,
        ("CTA", "cta_depth") => tree.cta_depth = whole(1, 30)?,
        ("CTA", "cta_min_leaf") => tree.cta_min_leaf = whole(1, 10_000_000)?,
        ("CTA", "cta_min_split") => tree.cta_min_split = whole(2, 10_000_000)?,
        ("RF" | "RFd" | "GBM" | "XGBOOST", "trees") => tree.trees = whole(1, 2500)?,
        ("RF" | "RFd" | "XGBOOST", "min_leaf") => tree.min_leaf = whole(1, 10_000_000)?,
        ("RF" | "RFd" | "XGBOOST", "mtry") => {
            tree.mtry = Some(whole(1, predictors)?);
        }
        ("RF" | "RFd" | "XGBOOST", "depth") => {
            tree.depth = whole(1, 20)?;
            if algo != "XGBOOST" && tree.rf_reference {
                tree.rf_depth_limit = Some(tree.depth);
            }
        }
        ("GBM", "gbm_depth") => tree.gbm_depth = whole(1, 20)?,
        ("GBM", "gbm_min_leaf") => tree.gbm_min_leaf = whole(1, 10_000_000)?,
        ("GBM", "gbm_shrinkage") => tree.gbm_shrinkage = real(f64::MIN_POSITIVE, 1.)?,
        ("GBM", "gbm_subsample") => tree.gbm_subsample = real(f64::MIN_POSITIVE, 1.)?,
        ("XGBOOST", "lambda") => tree.lambda = real(0., f64::MAX)?,
        ("XGBOOST", "gamma") => tree.gamma = real(0., f64::MAX)?,
        ("XGBOOST", "subsample") => tree.subsample = real(f64::MIN_POSITIVE, 1.)?,
        ("XGBOOST", "shrinkage") => tree.shrinkage = real(f64::MIN_POSITIVE, 1.)?,
        ("DNN", "dnn_layers") => {
            opt.dnn_layers = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
        }
        ("ANN", "ann_units") => opt.ann_units = whole(1, 256)?,
        ("ANN" | "DNN", "learning_rate") => opt.learning_rate = real(1e-6, 1.)?,
        ("ANN" | "DNN", "decay") => opt.decay = real(0., 10.)?,
        ("ANN" | "DNN", "epochs") => opt.epochs = Some(whole(1, 10_000)?),
        ("ANN" | "DNN", "batch") => {
            opt.batch = whole(1, 4096)?;
            opt.dnn_auto_batch = false;
        }
        ("GAM", "smoothing") => opt.smoothing = real(0.01, 10_000.)?,
        ("MARS", "mars_penalty") => opt.mars_penalty = real(0., 100.)?,
        ("FDA", "fda_penalty") => opt.fda_penalty = real(0., 100.)?,
        ("MAXENT", "maxent_iterations") => opt.maxent_iterations = whole(1, 100_000)?,
        ("MAXENT", "maxent_penalty") => opt.maxent_penalty = real(0.001, 10_000.)?,
        ("MAXNET", "maxnet_penalty") => opt.maxnet_penalty = real(0.001, 10_000.)?,
        ("MAXNET", "maxnet_features") => {
            opt.maxnet_features = value.as_str().ok_or_else(invalid)?.to_owned();
            opt.check_maxnet_predictors(predictors)
                .map_err(|_| invalid())?;
        }
        ("MAXNET", "maxnet_iterations") => {
            use sdmflow_engine::options::{MAX_MAXNET_ITERATIONS, MIN_MAXNET_ITERATIONS};
            opt.maxnet_iterations = whole(MIN_MAXNET_ITERATIONS, MAX_MAXNET_ITERATIONS)?;
        }
        ("SRE", "sre_quantile") => {
            cfg.sre_quantile = value
                .as_f64()
                .filter(|v| (0.0..0.5).contains(v))
                .ok_or_else(invalid)?
        }
        _ => return Err(invalid().into()),
    }
    opt.validate().map_err(|_| invalid().into())
}

pub(super) fn configure(p: &mut Project, algo: &str, point: &Value) -> Result<()> {
    for (key, value) in point.as_object().ok_or("SDMFLOW_TUNING_POINT")? {
        apply(p, algo, key, value)?;
    }
    Ok(())
}
