//! Null comparisons use directional normal tails, not empirical permutation p-values.
use super::{moments, Result, Summary};
use serde::{Deserialize, Serialize};
use statrs::function::erf::erfc;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NullTest {
    pub null_mean: Option<f64>,
    pub null_sd: Option<f64>,
    pub zscore: Option<f64>,
    pub pvalue: Option<f64>,
    pub mean_sd: Option<f64>,
    pub mean_zscore: Option<f64>,
    pub mean_pvalue: Option<f64>,
    pub n: usize,
    pub valid: usize,
    pub valid_sd: usize,
    pub spread: String,
    pub direction: String,
    pub status: String,
    pub mean_status: String,
    pub formula: String,
    pub mean_formula: String,
}

fn upper_tail(metric: &str) -> Result<bool> {
    match metric.strip_suffix(".avg").unwrap_or(metric) {
        "auc.val" | "auc.train" | "cbi.val" | "cbi.train" => Ok(true),
        "auc.diff" | "or.mtp" | "or.10p" => Ok(false),
        _ => Err(format!(
            "SDMFLOW_ENM_NULL_METRIC: 无法判定指标 {metric} 的单侧方向"
        )),
    }
}

fn effect(
    upper: bool,
    empirical: f64,
    avg: Option<f64>,
    sd: Option<f64>,
) -> (Option<f64>, Option<f64>, String) {
    let (Some(avg), Some(sd)) = (avg, sd) else {
        return (None, None, "insufficient_iterations".into());
    };
    if sd == 0. {
        return (None, None, "zero_null_sd".into());
    }
    let z = (empirical - avg) / sd;
    if !z.is_finite() {
        return (None, None, "non_finite_effect".into());
    }
    let tail = if upper { z } else { -z };
    let p = 0.5 * erfc(tail / std::f64::consts::SQRT_2);
    (Some(z), Some(p.clamp(0., 1.)), "ok".into())
}

fn sample(values: &[f64]) -> Result<(Option<f64>, Option<f64>)> {
    if values.is_empty() {
        return Ok((None, None));
    }
    let (mean, var) = moments(values, false)?;
    Ok((Some(mean), (values.len() > 1).then(|| var.sqrt())))
}

fn compare(
    metric: &str,
    empirical: f64,
    n: usize,
    values: &[f64],
    spreads: Option<&[f64]>,
) -> Result<NullTest> {
    let upper = upper_tail(metric)?;
    if !empirical.is_finite() {
        return Err("SDMFLOW_ENM_NULL_EMPIRICAL: 实测统计值须有限".into());
    }
    let (null_mean, mean_sd) = sample(values)?;
    let (spread, valid_sd, null_sd) = match spreads {
        Some(s) => ("sd_of_fold_sds", s.len(), sample(s)?.1),
        None => ("sd_of_values", values.len(), mean_sd),
    };
    let (zscore, pvalue, status) = effect(upper, empirical, null_mean, null_sd);
    let (mean_zscore, mean_pvalue, mean_status) = effect(upper, empirical, null_mean, mean_sd);
    let mean_formula = "(empirical - mean(null_values)) / sd(null_values)";
    let formula = if spreads.is_some() {
        "(empirical - mean(null_fold_means)) / sd(null_fold_sds)"
    } else {
        mean_formula
    };
    Ok(NullTest {
        null_mean,
        null_sd,
        zscore,
        pvalue,
        mean_sd,
        mean_zscore,
        mean_pvalue,
        n,
        valid: values.len(),
        valid_sd,
        direction: if upper { "upper" } else { "lower" }.into(),
        spread: spread.into(),
        status,
        mean_status,
        formula: formula.into(),
        mean_formula: mean_formula.into(),
    })
}

pub fn null_test(metric: &str, empirical: f64, random: &[Option<f64>]) -> Result<NullTest> {
    let values = random.iter().flatten().copied().collect::<Vec<_>>();
    compare(metric, empirical, random.len(), &values, None)
}

/// ENMnulls.R 2.0.6 lines 392–395 takes the SD of the per-iteration fold
/// SDs. Also report the SD of iteration averages for an explicit comparison.
pub fn null_folds(metric: &str, empirical: f64, random: &[Summary]) -> Result<NullTest> {
    if random
        .iter()
        .any(|r| r.valid > r.n || r.sd.is_some_and(|v| !v.is_finite() || v < 0.))
    {
        return Err("SDMFLOW_ENM_NULL_FOLDS: 有效折数量或折间标准差无效".into());
    }
    let values = random.iter().filter_map(|v| v.avg).collect::<Vec<_>>();
    if matches!(metric, "auc.train" | "cbi.train") {
        return compare(metric, empirical, random.len(), &values, None);
    }
    let sds = random.iter().filter_map(|v| v.sd).collect::<Vec<_>>();
    compare(metric, empirical, random.len(), &values, Some(&sds))
}
