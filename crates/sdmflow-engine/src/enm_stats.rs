//! ENMeval 2.0.6 presence/background diagnostics. Model fitting, partitioning
//! and independent test data stay outside this module.
use crate::evaluation::{correlation, rank};
use serde::{Deserialize, Serialize};

mod environment;
mod nulls;
pub use environment::{clamp, clamp_row, overlap, Mess, Overlap};
pub use nulls::{null_folds, null_test, NullTest};

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Train {
    pub auc_train: f64,
    pub cbi_train: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cbi_note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fold {
    pub auc_train: f64,
    pub auc_val: f64,
    pub auc_diff: f64,
    pub cbi_val: Option<f64>,
    pub or_mtp: f64,
    pub or_10p: Option<f64>,
    pub threshold_mtp: f64,
    pub threshold_10p: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cbi_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub or_10p_note: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Summary {
    pub avg: Option<f64>,
    pub sd: Option<f64>,
    pub n: usize,
    pub valid: usize,
}

fn sorted(values: &[f64]) -> Result<Vec<f64>> {
    if values.is_empty() || values.iter().any(|x| !x.is_finite()) {
        return Err("SDMFLOW_ENM_SCORES: 出现点和背景预测均须非空且为有限数值".into());
    }
    let mut scores = values.to_vec();
    scores.sort_unstable_by(f64::total_cmp);
    Ok(scores)
}

// For each presence add one win per lower background and half for ties.
fn rank_auc(occ: &[f64], bg: &[f64]) -> f64 {
    let wins = occ
        .iter()
        .map(|v| {
            let less = bg.partition_point(|b| b < v);
            let through = bg.partition_point(|b| b <= v);
            (less + through) as f64 * 0.5
        })
        .sum::<f64>();
    wins / (occ.len() as f64 * bg.len() as f64)
}

pub fn auc(occ: &[f64], bg: &[f64]) -> Result<f64> {
    Ok(rank_auc(&sorted(occ)?, &sorted(bg)?))
}

fn count_in(values: &[f64], lo: f64, hi: f64) -> usize {
    values.partition_point(|&x| x <= hi) - values.partition_point(|&x| x < lo)
}

// ecospat 4.1.4 default: closed windows over the background + presences.
// Keep the *last* member of each equal run. Its final comparison uses a
// logical TRUE sentinel (numeric 1), so a trailing ratio of 1 is excluded.
fn boyce(occ: &[f64], bg: &[f64]) -> Option<f64> {
    let lo = occ[0].min(bg[0]);
    let hi = occ[occ.len() - 1].max(bg[bg.len() - 1]);
    let width = (hi - lo) / 10.;
    let step = (hi - lo - width) / 100.;
    if step <= 0. || !step.is_finite() {
        return None;
    }
    let mut ratios = Vec::with_capacity(101);
    for i in 0..=100 {
        let start = (lo + step * i as f64).min(hi - width) + if i == 100 { 1. } else { 0. };
        let end = start + width;
        let pos = count_in(occ, start, end);
        let available = pos + count_in(bg, start, end);
        if available == 0 {
            continue;
        }
        let observed = pos as f64 / occ.len() as f64;
        let expected = available as f64 / (bg.len() + occ.len()) as f64;
        let ratio = ((observed / expected) * 1e10).round_ties_even() / 1e10;
        if ratios.last() != Some(&ratio) {
            ratios.push(ratio);
        }
    }
    if ratios.last() == Some(&1.) {
        ratios.pop();
    }
    let order = (0..ratios.len()).map(|i| i as f64).collect::<Vec<_>>();
    correlation(&order, &rank(&ratios)).map(|r| (r * 1000.).round_ties_even() / 1000.)
}

pub fn cbi(occ: &[f64], bg: &[f64]) -> Result<Option<f64>> {
    Ok(boyce(&sorted(occ)?, &sorted(bg)?))
}

fn cbi_note(value: Option<f64>, jackknife: bool) -> Option<String> {
    if jackknife {
        Some("jackknife".into())
    } else if value.is_none() {
        Some("insufficient_boyce_variation".into())
    } else {
        None
    }
}

pub fn train(occ: &[f64], bg: &[f64]) -> Result<Train> {
    let occ = sorted(occ)?;
    let bg = sorted(bg)?;
    let cbi_train = boyce(&occ, &bg);
    Ok(Train {
        auc_train: rank_auc(&occ, &bg),
        cbi_train,
        cbi_note: cbi_note(cbi_train, false),
    })
}

// ENMeval calc.10p.trainThresh uses a descending order statistic, not
// interpolated quantiles. For n=1 its descending rank is zero (undefined).
fn tenth(sorted_occ: &[f64]) -> Option<f64> {
    sorted_occ.get((sorted_occ.len() / 10).max(1)).copied()
}

pub fn threshold_10p(train_occ: &[f64]) -> Result<Option<f64>> {
    Ok(tenth(&sorted(train_occ)?))
}

/// Supply the same full background twice for validation.bg="full", or the
/// corresponding training and validation backgrounds for "partition".
pub fn fold(
    train_occ: &[f64],
    val_occ: &[f64],
    train_bg: &[f64],
    val_bg: &[f64],
    absolute_diff: bool,
    jackknife: bool,
) -> Result<Fold> {
    let training = sorted(train_occ)?;
    let held = sorted(val_occ)?;
    let background = sorted(train_bg)?;
    let additional = if std::ptr::eq(train_bg, val_bg) {
        None
    } else {
        Some(sorted(val_bg)?)
    };
    let validation = additional.as_deref().unwrap_or(&background);
    let auc_train = rank_auc(&training, &background);
    let auc_val = rank_auc(&held, validation);
    let diff = auc_train - auc_val;
    let cbi_val = if jackknife {
        None
    } else {
        boyce(&held, validation)
    };
    let omission = |cut: f64| held.partition_point(|x| *x < cut) as f64 / held.len() as f64;
    let threshold_mtp = training[0];
    let threshold_10p = tenth(&training);
    Ok(Fold {
        auc_train,
        auc_val,
        auc_diff: if absolute_diff { diff.abs() } else { diff },
        cbi_val,
        threshold_mtp,
        threshold_10p,
        or_mtp: omission(threshold_mtp),
        or_10p: threshold_10p.map(omission),
        cbi_note: cbi_note(cbi_val, jackknife),
        or_10p_note: threshold_10p
            .is_none()
            .then(|| "insufficient_training_presences".into()),
    })
}

fn moments(values: &[f64], jackknife: bool) -> Result<(f64, f64)> {
    let n = values.len() as f64;
    if n == 0. || values.iter().any(|v| !v.is_finite()) {
        return Err("SDMFLOW_ENM_SUMMARY: 请提供有限的统计量".into());
    }
    // Center first so repeated fractional values have variance exactly zero.
    let origin = values[0];
    let avg = origin + values.iter().map(|v| v - origin).sum::<f64>() / n;
    let ss = values.iter().map(|v| (v - avg).powi(2)).sum::<f64>();
    let var = if jackknife {
        ss * ((n - 1.) / n)
    } else if n == 1. {
        0.
    } else {
        ss / (n - 1.)
    };
    if !avg.is_finite() || !var.is_finite() {
        return Err("SDMFLOW_ENM_SUMMARY_RANGE: 统计值超出范围".into());
    }
    Ok((avg, var))
}

pub fn corrected_var(values: &[f64]) -> Result<f64> {
    Ok(moments(values, true)?.1)
}

/// Any missing fold suppresses the aggregate, as in ENMevaluate. Null-model
/// aggregation instead explicitly omits missing iterations (see null_test).
pub fn summary(values: &[Option<f64>], jackknife: bool) -> Result<Summary> {
    let n = values.len();
    let numbers = values.iter().flatten().copied().collect::<Vec<_>>();
    let valid = numbers.len();
    if n == 0 || numbers.iter().any(|x| !x.is_finite()) {
        return Err("SDMFLOW_ENM_SUMMARY: 需要至少一折，缺失值请用 None 表示".into());
    }
    if n != valid {
        return Ok(Summary {
            n,
            valid,
            avg: None,
            sd: None,
        });
    }
    let (avg, var) = moments(&numbers, jackknife)?;
    Ok(Summary {
        n,
        valid,
        avg: Some(avg),
        sd: (n > 1).then(|| var.sqrt()),
    })
}
