//! biomod2 GLM selection on the caller's training data only.
use super::{Encoding, Result, TrainingData};
use crate::options::GlmTuning;
use serde::{Deserialize, Serialize};

mod fit;
mod matrix;
mod search;
use fit::{Family, Fitter, Mode};
use matrix::Scope;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub formula_type: String,
    pub interaction_level: usize,
    pub score: Option<f64>,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub change: String,
    pub rank: usize,
    pub deviance: f64,
    pub criterion: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlmSelection {
    pub n_train: usize,
    pub predictors: usize,
    pub metric_eval: String,
    pub criterion: String,
    pub k: f64,
    pub penalty_basis: String,
    pub selected_type: String,
    pub interaction_level: usize,
    pub formula: String,
    pub terms: Vec<String>,
    pub candidates: Vec<Candidate>,
    pub steps: Vec<Step>,
    pub rejected: Vec<String>,
    pub warnings: Vec<String>,
    pub attempted_fits: usize,
    pub final_criterion: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunedGlm {
    pub selection: GlmSelection,
    encoding: Encoding,
    center: Vec<f64>,
    scale: Vec<f64>,
    beta: Vec<f64>,
    family: Family,
}

impl TunedGlm {
    pub(super) fn fit(
        d: &TrainingData,
        response: &str,
        formula: &str,
        interactions: usize,
        factors: &[String],
        options: &GlmTuning,
    ) -> Result<Self> {
        options.validate_for(response, formula)?;
        let p = d.n_features();
        if p == 0 || p > 64 || interactions > 3 {
            return Err("SDMFLOW_GLM_SCOPE: 需要 1 至 64 个变量，最多四阶交互".into());
        }
        let mut fitter = Fitter::new(d, response)?;
        let mut audit = GlmSelection::new(d, formula, interactions, fitter.family, options);
        if options.do_formula {
            search::formula(d, factors, &mut fitter, &mut audit)?;
        }
        let scope = Scope::build(d, &audit.selected_type, audit.interaction_level, factors)?;
        let selected = if options.do_step_aic {
            search::step(&scope, &mut fitter, &mut audit)?
        } else {
            (0..scope.groups.len()).collect()
        };
        let model = fitter.fit(&scope, &selected, Mode::Fit)?;
        audit.attempted_fits = fitter.fits;
        audit.final_criterion = fitter.criterion(&model, audit.k)?;
        audit.terms = scope.labels(&selected);
        audit.formula = if audit.terms.is_empty() {
            "resp ~ 1".into()
        } else {
            format!("resp ~ {}", audit.terms.join(" + "))
        };
        let ids = scope.ids(&selected);
        Ok(Self {
            selection: audit,
            encoding: scope.subset(&ids),
            center: ids.iter().map(|&i| scope.centers[i]).collect(),
            scale: ids.iter().map(|&i| scope.scales[i]).collect(),
            beta: model.beta,
            family: fitter.family,
        })
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        let Ok(row) = self.encoding.transform(x) else {
            return f64::NAN;
        };
        if row.len() + 1 != self.beta.len()
            || row.len() != self.center.len()
            || row.len() != self.scale.len()
        {
            return f64::NAN;
        }
        let eta = self.beta[0]
            + row
                .iter()
                .enumerate()
                .map(|(j, &v)| self.beta[j + 1] * ((v - self.center[j]) / self.scale[j]))
                .sum::<f64>();
        self.family.mean(eta)
    }
}

impl GlmSelection {
    fn new(
        d: &TrainingData,
        formula: &str,
        interactions: usize,
        family: Family,
        rule: &GlmTuning,
    ) -> Self {
        let (n, p) = (d.n_samples(), d.n_features());
        let (k, basis) = match rule.metric_aic.as_str() {
            "BIC" => ((p as f64).ln(), "log_predictors"),
            "BIC_n" => ((n as f64).ln(), "log_training_rows"),
            _ => (2., "constant_2"),
        };
        let mut warnings = vec![];
        if rule.metric_aic == "BIC" {
            warnings
                .push("biomod2 的 BIC 使用 ln(输入环境变量数)，标准样本量口径请选 BIC_n。".into());
        }
        if rule.do_formula {
            warnings.push(
                "按 bm_Tuning 比较同一训练子集上的无权连接尺度预测，评分不代表独立验证。".into(),
            );
            if rule.metric_eval == "ROC" {
                warnings.push("ROC 兼容别名按 AUCroc 计算。".into());
            }
        }
        if rule.do_step_aic
            && family == Family::Binomial
            && d.weights
                .as_ref()
                .is_some_and(|w| w.iter().any(|x| x.fract() != 0.))
        {
            warnings.push(
                "与 R 的二项 GLM 一致，离差使用原始权重，信息准则使用取整后的试验次数。".into(),
            );
        }
        Self {
            n_train: n,
            predictors: p,
            metric_eval: rule.metric(family == Family::Binomial).into(),
            criterion: rule.metric_aic.clone(),
            k,
            penalty_basis: basis.into(),
            selected_type: formula.into(),
            interaction_level: interactions.min(p - 1),
            formula: String::new(),
            terms: vec![],
            candidates: vec![],
            steps: vec![],
            rejected: vec![],
            warnings,
            attempted_fits: 0,
            final_criterion: 0.,
        }
    }
}
