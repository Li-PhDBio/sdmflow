//! Candidate assessment for native MAXNET. Never derive a raw likelihood from
//! logistic suitability. See ENMeval's aic.maxent documentation and Warren &
//! Seifert (2011), doi:10.1890/10-1171.1.
use crate::{evaluation::quantile, model_trait::compute_metrics};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Criterion {
    Auc,
    Or10,
    OrMtp,
    Ncoef,
    Aicc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    TrainingBackground,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub order: Vec<Criterion>,
    #[serde(default)]
    pub aicc_domain: Option<Domain>,
    #[serde(default)]
    pub max_or10: Option<f64>,
    #[serde(default)]
    pub require_convergence: bool,
    #[serde(default)]
    pub retain_candidates: bool,
}

#[derive(Debug, Copy, Clone, Serialize)]
pub struct Summary {
    pub auc: f64,
    pub or10: f64,
    pub or_mtp: f64,
    pub ncoef: usize,
    pub aicc: Option<f64>,
    pub converged: bool,
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        if self.order.is_empty()
            || self.order.len() > 5
            || self
                .order
                .iter()
                .enumerate()
                .any(|(i, k)| self.order[..i].contains(k))
        {
            return Err("SDMFLOW_CHOICE_ORDER: 排序字段不能为空或重复".into());
        }
        if self.max_or10.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
            return Err("SDMFLOW_CHOICE_OR10: 遗漏率上限必须在 0 至 1 之间".into());
        }
        if self.order.contains(&Criterion::Aicc) && self.aicc_domain.is_none() {
            return Err("SDMFLOW_CHOICE_DOMAIN: 按 AICc 排序必须明确训练背景域".into());
        }
        Ok(())
    }

    pub fn exclusion(&self, summary: &Summary) -> Option<&'static str> {
        if self.require_convergence && !summary.converged {
            return Some("not_converged");
        }
        if self.max_or10.is_some_and(|limit| summary.or10 > limit) {
            return Some("or10_above_limit");
        }
        if self.order.contains(&Criterion::Aicc) && summary.aicc.is_none() {
            return Some("aicc_unavailable");
        }
        None
    }

    /// Ascending preference, with the first candidate winning exact ties.
    pub fn compare(&self, a: &Summary, b: &Summary) -> Ordering {
        for criterion in &self.order {
            let order = match criterion {
                Criterion::Auc => b.auc.total_cmp(&a.auc),
                Criterion::Or10 => a.or10.total_cmp(&b.or10),
                Criterion::OrMtp => a.or_mtp.total_cmp(&b.or_mtp),
                Criterion::Ncoef => a.ncoef.cmp(&b.ncoef),
                Criterion::Aicc => a
                    .aicc
                    .unwrap_or(f64::INFINITY)
                    .total_cmp(&b.aicc.unwrap_or(f64::INFINITY)),
            };
            if !order.is_eq() {
                return order;
            }
        }
        Ordering::Equal
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Information {
    pub log_normalizer: f64,
    pub log_likelihood: f64,
    pub aic: f64,
    pub aicc: f64,
}

/// Conditional point likelihood over explicitly supplied, equally weighted
/// background quadrature rows. The normalization is performed in log space.
pub fn information_criterion(
    log_occurrences: &[f64],
    log_background: &[f64],
    ncoef: usize,
) -> Result<Information, String> {
    if log_occurrences.len().saturating_sub(1) <= ncoef {
        return Err("insufficient_presences".into());
    }
    if log_background.is_empty() {
        return Err("empty_background".into());
    }
    if log_occurrences
        .iter()
        .chain(log_background)
        .any(|x| !x.is_finite())
    {
        return Err("invalid_raw_intensity".into());
    }
    let anchor = log_background
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let shifted = log_background
        .iter()
        .map(|x| (x - anchor).exp())
        .sum::<f64>()
        .ln();
    let ll = log_occurrences
        .iter()
        .map(|v| (v - anchor) - shifted)
        .sum::<f64>();
    let k = ncoef as f64;
    let n = log_occurrences.len() as f64;
    let aic = 2. * (k - ll);
    let aicc = aic + 2. * k * (k + 1.) / (n - k - 1.);
    if !aicc.is_finite() || !(anchor + shifted).is_finite() {
        return Err("invalid_raw_intensity".into());
    }
    Ok(Information {
        log_normalizer: anchor + shifted,
        log_likelihood: ll,
        aic,
        aicc,
    })
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct FoldStatistics {
    pub training_presences: usize,
    pub validation_presences: usize,
    pub validation_negatives: usize,
    pub mtp_threshold: f64,
    pub p10_threshold: f64,
    pub omitted_mtp: usize,
    pub omitted10: usize,
    pub or_mtp: f64,
    pub or10: f64,
    pub auc: f64,
}

/// Training presence scores set both cutoffs. A score exactly on a cutoff
/// stays included. Validation background points enter AUC, not omission rates.
pub fn fold_statistics(
    training_presence: &[f64],
    labels: &[f64],
    scores: &[f64],
) -> Result<FoldStatistics, String> {
    if training_presence.is_empty()
        || labels.len() != scores.len()
        || labels.iter().any(|&x| x != 0. && x != 1.)
        || training_presence
            .iter()
            .chain(scores)
            .any(|x| !(0.0..=1.0).contains(x))
    {
        return Err("SDMFLOW_CHOICE_INPUT: 折内评分或标签无效".into());
    }
    let positives = labels.iter().filter(|&&x| x == 1.).count();
    if positives == 0 || positives == labels.len() {
        return Err("SDMFLOW_CHOICE_SINGLE_CLASS: 验证折须包含两类记录".into());
    }
    let mut training = training_presence.to_vec();
    training.sort_unstable_by(f64::total_cmp);
    let mtp = training[0];
    let p10 = quantile(&training, 0.1);
    let omitted = |cutoff: f64| {
        labels
            .iter()
            .zip(scores)
            .filter(|(y, v)| **y == 1. && **v < cutoff)
            .count()
    };
    let low = omitted(mtp);
    let tenth = omitted(p10);
    Ok(FoldStatistics {
        training_presences: training.len(),
        validation_presences: positives,
        validation_negatives: labels.len() - positives,
        mtp_threshold: mtp,
        p10_threshold: p10,
        omitted_mtp: low,
        omitted10: tenth,
        or_mtp: low as f64 / positives as f64,
        or10: tenth as f64 / positives as f64,
        auc: compute_metrics(labels, scores, 0.5).auc,
    })
}
