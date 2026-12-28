use serde::{Deserialize, Serialize};
use statrs::distribution::{ContinuousCDF, StudentsT};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Estimates {
    pub mean: f64,
    pub weighted: f64,
    pub median: f64,
    pub committee: f64,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    pub cv: Option<f64>,
}

impl Estimates {
    pub fn pick(&self, method: &str) -> Option<f64> {
        match method {
            "EMmean" => Some(self.mean),
            "EMmedian" => Some(self.median),
            "EMca" => Some(self.committee),
            "EMwmean" => Some(self.weighted),
            "EMci_lower" => self.lower,
            "EMci_upper" => self.upper,
            "EMcv" => self.cv,
            _ => None,
        }
    }
}
pub fn critical(n: usize, alpha: f64) -> Result<Option<f64>, String> {
    if n == 0 || !(0. < alpha && alpha < 1.) {
        return Err("SDMFLOW_INVALID_CONFIDENCE".into());
    }
    if n == 1 {
        return Ok(None);
    }
    let t = StudentsT::new(0., 1., (n - 1) as f64)
        .map_err(|e| e.to_string())?
        .inverse_cdf(1. - alpha / 2.);
    if !t.is_finite() {
        return Err("SDMFLOW_INVALID_CRITICAL_VALUE".into());
    }
    Ok(Some(t / (n as f64).sqrt()))
}
pub fn biomod_critical(n: usize, alpha: f64) -> Result<Option<f64>, String> {
    if n == 0 || !(0. < alpha && alpha < 1.) {
        return Err("SDMFLOW_INVALID_CONFIDENCE".into());
    }
    if n == 1 {
        return Ok(None);
    }
    let t = StudentsT::new(0., 1., (n + 1) as f64)
        .map_err(|e| e.to_string())?
        .inverse_cdf(1. - alpha / 2.);
    if !t.is_finite() {
        return Err("SDMFLOW_INVALID_CRITICAL_VALUE".into());
    }
    Ok(Some(t / (n as f64).sqrt()))
}
pub fn combine(p: &[f64], weights: &[f64], cuts: &[f64], alpha: f64) -> Result<Estimates, String> {
    summarize(p, weights, cuts, critical(p.len(), alpha)?)
}
pub fn summarize(
    p: &[f64],
    weights: &[f64],
    cuts: &[f64],
    ci: Option<f64>,
) -> Result<Estimates, String> {
    if p.iter().any(|v| !(0. ..=1.).contains(v)) {
        return Err("SDMFLOW_INVALID_PROBABILITY".into());
    }
    statistics(p, weights, cuts, ci)
}
/// 用存档中的权重重新归一化，兼容旧版逐个舍入后总和不为 1 的模型。
pub fn weighted_prediction(values: &[f64], weights: &[f64], binary: bool) -> Result<f64, String> {
    if values.is_empty()
        || values.len() != weights.len()
        || values
            .iter()
            .any(|x| !x.is_finite() || binary && !(0.0..=1.).contains(x))
        || weights.iter().any(|x| !x.is_finite() || *x < 0.)
    {
        return Err("SDMFLOW_INVALID_ENSEMBLE".into());
    }
    let sum = weights.iter().sum::<f64>();
    let y = values.iter().zip(weights).map(|(v, w)| v * w).sum::<f64>() / sum;
    if sum <= 0. || !sum.is_finite() || !y.is_finite() {
        return Err("SDMFLOW_INVALID_ENSEMBLE_WEIGHT".into());
    }
    Ok(if binary { y.clamp(0., 1.) } else { y })
}
pub fn statistics(
    p: &[f64],
    weights: &[f64],
    cuts: &[f64],
    ci: Option<f64>,
) -> Result<Estimates, String> {
    if p.is_empty()
        || p.len() != weights.len()
        || p.len() != cuts.len()
        || p.iter().any(|v| !v.is_finite())
        || cuts.iter().any(|v| !(0. ..=1.).contains(v))
        || weights.iter().any(|&v| !v.is_finite() || v < 0.)
    {
        return Err("SDMFLOW_INVALID_ENSEMBLE".into());
    }
    let sum = weights.iter().sum::<f64>();
    if sum <= 0. || !sum.is_finite() {
        return Err("SDMFLOW_INVALID_ENSEMBLE_WEIGHT".into());
    }
    let n = p.len() as f64;
    let mean = p.iter().sum::<f64>() / n;
    let weighted = p.iter().zip(weights).map(|(v, w)| v * w).sum::<f64>() / sum;
    let committee = p.iter().zip(cuts).filter(|(v, t)| v >= t).count() as f64 / n;
    let mut sorted = p.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = crate::evaluation::quantile(&sorted, 0.5);
    let sd = if p.len() > 1 {
        Some((p.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.)).sqrt())
    } else {
        None
    };
    let cv = sd.and_then(|v| (mean != 0.).then_some(v / mean));
    let span = sd.zip(ci).map(|(s, v)| s * v);
    Ok(Estimates {
        mean,
        weighted,
        median,
        committee,
        cv,
        lower: span.map(|v| mean - v),
        upper: span.map(|v| mean + v),
    })
}
pub fn vote(classes: &[usize]) -> Result<(usize, f64), String> {
    let mut counts = BTreeMap::<usize, usize>::new();
    for &c in classes {
        *counts.entry(c).or_default() += 1;
    }
    let (class, n) = counts
        .into_iter()
        .rev()
        .max_by_key(|(_, n)| *n)
        .ok_or("SDMFLOW_EMPTY_VOTE")?;
    Ok((class, n as f64 / classes.len() as f64))
}

#[cfg(test)]
mod released_weight_tests {
    #[test]
    fn legacy_rounded_weights_do_not_expand_the_probability_domain() {
        let y = super::weighted_prediction(&[1.; 6], &[0.167; 6], true).unwrap();
        assert_eq!(y, 1.);
        assert!(super::weighted_prediction(&[1.01], &[1.], true).is_err());
        assert!(super::weighted_prediction(&[0.5], &[0.], true).is_err());
        assert_eq!(
            super::weighted_prediction(&[120., 240.], &[1., 1.], false).unwrap(),
            180.
        );
    }
}
