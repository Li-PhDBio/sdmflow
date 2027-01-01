//! Standalone biomod2 statistics. No model fitting or project state is required.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod abundance;
mod binary;
pub(crate) use binary::glm_link_tss;
mod curves;

pub const MAX_ROWS: usize = 250_000;
pub const MAX_THRESHOLDS: usize = 10_000;
pub const MAX_METRICS: usize = 26;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    #[default]
    #[serde(rename = "bm_FindOptimStat")]
    FindOptimStat,
    #[serde(rename = "bm_CalculateStatBin")]
    CalculateStatBin,
    #[serde(rename = "bm_CalculateStatAbun")]
    CalculateStatAbun,
    #[serde(rename = "bm_BinaryTransformation")]
    BinaryTransformation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Threshold {
    One(f64),
    Many(Vec<f64>),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contingency {
    pub tp: usize,
    pub tn: usize,
    pub fp: usize,
    #[serde(rename = "fn")]
    pub fn_: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    pub operation: Operation,
    pub metrics: Vec<String>,
    pub obs: Vec<Option<f64>>,
    #[serde(alias = "data")]
    pub fit: Vec<Option<f64>>,
    #[serde(alias = "nb.thresh")]
    pub nb_thresh: usize,
    pub threshold: Option<Threshold>,
    #[serde(alias = "boyce.bg.env")]
    pub boyce_bg_env: Option<Vec<Option<f64>>>,
    #[serde(alias = "mpa.perc")]
    pub mpa_perc: f64,
    pub k: Option<usize>,
    pub levels: Vec<i64>,
    pub contingency: Option<Contingency>,
    #[serde(alias = "do.filtering")]
    pub do_filtering: bool,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            operation: Operation::FindOptimStat,
            metrics: vec![],
            obs: vec![],
            fit: vec![],
            nb_thresh: 100,
            threshold: None,
            boyce_bg_env: None,
            mpa_perc: 0.9,
            k: None,
            levels: vec![],
            contingency: None,
            do_filtering: false,
        }
    }
}

impl Request {
    /// Append one original row without shifting missing values. Transformations only use fit.
    pub fn push_row(&mut self, obs: Option<f64>, fit: Option<f64>) -> Result<()> {
        if self.fit.len() >= MAX_ROWS || self.obs.len() >= MAX_ROWS {
            return Err("SDMFLOW_STATS_SIZE: 最多 250000 行".into());
        }
        if self.operation != Operation::BinaryTransformation {
            self.obs.push(obs);
        }
        self.fit.push(fit);
        Ok(())
    }

    fn thresholds(&self) -> Option<&[f64]> {
        match self.threshold.as_ref()? {
            Threshold::One(t) => Some(std::slice::from_ref(t)),
            Threshold::Many(v) => Some(v),
        }
    }

    fn metric_names(&self) -> Result<Vec<&str>> {
        if self.metrics.len() > MAX_METRICS {
            return Err("SDMFLOW_STATS_METRICS: 指标数量超限".into());
        }
        if self.operation == Operation::BinaryTransformation {
            return Ok(vec![]);
        }
        if self.metrics.is_empty() {
            return Ok(vec![if self.operation == Operation::CalculateStatAbun {
                "RMSE"
            } else {
                "TSS"
            }]);
        }
        let mut seen = BTreeSet::new();
        for key in &self.metrics {
            if !seen.insert(key) {
                return Err(format!("SDMFLOW_STATS_DUPLICATE: 指标 {key} 重复"));
            }
            let allowed = match self.operation {
                Operation::CalculateStatBin => binary::SIMPLE.contains(&key.as_str()),
                Operation::CalculateStatAbun => abundance::handles(key),
                _ => abundance::handles(key) || binary::handles(key),
            };
            if !allowed {
                return Err(format!("SDMFLOW_STATS_METRIC: 当前入口不支持指标 {key}"));
            }
        }
        Ok(self.metrics.iter().map(String::as_str).collect())
    }

    fn check(&self) -> Result<()> {
        if self.obs.len() > MAX_ROWS
            || self.fit.len() > MAX_ROWS
            || self
                .boyce_bg_env
                .as_ref()
                .is_some_and(|v| v.len() > MAX_ROWS)
        {
            return Err("SDMFLOW_STATS_SIZE: 每个输入向量最多 250000 行".into());
        }
        if !(1..=MAX_THRESHOLDS).contains(&self.nb_thresh) || !(0. ..=1.).contains(&self.mpa_perc) {
            return Err(
                "SDMFLOW_STATS_OPTIONS: nb_thresh 须为 1 至 10000，mpa_perc 须为 0 至 1".into(),
            );
        }
        if let Some(t) = self.thresholds() {
            if t.is_empty()
                || t.len() > MAX_THRESHOLDS
                || t.iter().any(|v| !v.is_finite())
                || self.operation != Operation::FindOptimStat && t.len() != 1
            {
                return Err(
                    "SDMFLOW_STATS_THRESHOLD: 请提供有限阈值，仅最优搜索可使用 1 至 10000 个候选值"
                        .into(),
                );
            }
        }
        if self.levels.len() > 65536 || self.k.is_some_and(|v| v > i32::MAX as usize) {
            return Err("SDMFLOW_STATS_OPTIONS: 类别数量或 k 超限".into());
        }
        if self.contingency.is_some()
            && (self.operation != Operation::CalculateStatBin
                || !self.obs.is_empty()
                || !self.fit.is_empty()
                || self.threshold.is_some())
        {
            return Err("SDMFLOW_STATS_CONTINGENCY: 仅二元直接评分可单独提供混淆矩阵".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stat {
    pub metric_eval: String,
    pub best_stat: Option<f64>,
    pub raw_stat: Option<f64>,
    pub cutoff: Option<f64>,
    pub sensitivity: Option<f64>,
    pub specificity: Option<f64>,
    pub status: String,
}

impl Stat {
    fn new(metric: &str, score: Option<f64>) -> Self {
        let v = score.filter(|x| x.is_finite());
        let state = if v.is_some() {
            "ok"
        } else if score.is_some_and(f64::is_infinite) {
            "infinite"
        } else {
            "undefined"
        };
        Self {
            metric_eval: metric.into(),
            best_stat: v,
            raw_stat: v,
            cutoff: None,
            sensitivity: None,
            specificity: None,
            status: state.into(),
        }
    }
    fn missing(metric: &str, reason: &str) -> Self {
        Self {
            status: reason.into(),
            ..Self::new(metric, None)
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub operation: Operation,
    pub n_input: usize,
    pub n_used: usize,
    pub omitted: usize,
    pub results: Vec<Stat>,
    pub transformed: Vec<Option<f64>>,
    pub warnings: Vec<String>,
}

pub fn evaluate(req: &Request) -> Result<Report> {
    req.check()?;
    let keys = req.metric_names()?;
    let mut out = Report {
        operation: req.operation,
        n_input: req.fit.len(),
        ..Default::default()
    };
    if req.operation == Operation::BinaryTransformation {
        transform(req, &mut out)?;
        return Ok(out);
    }
    if let Some(counts) = req.contingency {
        let count = counts.total()?;
        out.n_input = count;
        out.n_used = count;
        out.results = keys.into_iter().map(|k| counts.report(k, None)).collect();
        return Ok(out);
    }
    if req.obs.len() != req.fit.len() {
        return Err("SDMFLOW_STATS_LENGTH: obs 与 fit 长度不一致".into());
    }
    let (y, x): (Vec<f64>, Vec<f64>) = req
        .obs
        .iter()
        .zip(&req.fit)
        .filter_map(|(&a, &b)| a.zip(b))
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .unzip();
    out.n_used = y.len();
    out.omitted = out.n_input - out.n_used;
    if out.omitted != 0 {
        out.warnings
            .push(format!("有 {} 对观测或预测值缺失。", out.omitted));
    }
    if y.is_empty() {
        out.results = keys
            .into_iter()
            .map(|k| Stat::missing(k, "missing_data"))
            .collect();
        return Ok(out);
    }
    let mut scores = abundance::calculate(req, &keys, &y, &x, &mut out.warnings)?;
    if keys.iter().any(|k| binary::handles(k)) {
        scores.extend(binary::calculate(req, &keys, &y, &x, &mut out.warnings)?);
    }
    for key in keys {
        let i = scores
            .iter()
            .position(|v| v.metric_eval == key)
            .ok_or("SDMFLOW_STATS_RESULT")?;
        out.results.push(scores.swap_remove(i));
    }
    Ok(out)
}

fn transform(req: &Request, out: &mut Report) -> Result<()> {
    if req.fit.is_empty() {
        return Err("SDMFLOW_STATS_EMPTY: 需要输入预测向量".into());
    }
    let cut = req.thresholds().map(|t| t[0]);
    if cut.is_none() {
        out.warnings.push("阈值缺失，整列转换结果均为空。".into());
    }
    out.transformed = req
        .fit
        .iter()
        .map(|x| {
            let v = x.filter(|v| v.is_finite())?;
            out.n_used += 1;
            Some(crate::evaluation::threshold(v, cut?, req.do_filtering))
        })
        .collect();
    out.omitted = out.n_input - out.n_used;
    Ok(())
}
