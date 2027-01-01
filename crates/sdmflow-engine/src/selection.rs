use crate::evaluation;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Selection {
    pub cutoff: f64,
    pub calibration: f64,
    pub validation: Option<f64>,
    pub evaluation: Option<f64>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Ranking {
    pub auc: Option<Selection>,
    pub tss: Option<Selection>,
}

fn quantized(values: &[f64]) -> Vec<f64> {
    values
        .iter()
        .map(|x| (x * 1000.).round_ties_even() / 1000.)
        .collect()
}
fn rounded(v: f64) -> f64 {
    evaluation::milli(v)
}

pub fn roc_cutoff(y: &[f64], p: &[f64]) -> Result<f64, String> {
    if y.len() != p.len()
        || y.iter().any(|&v| v != 0. && v != 1.)
        || p.iter().any(|v| !(0. ..=1.).contains(v))
    {
        return Err("SDMFLOW_INVALID_BINARY".into());
    }
    let pos = y.iter().sum::<f64>();
    let neg = y.len() as f64 - pos;
    if pos == 0. || neg == 0. {
        return Err("SDMFLOW_SINGLE_CLASS".into());
    }
    let mut ids: Vec<_> = (0..p.len()).collect();
    ids.sort_unstable_by(|&a, &b| p[a].total_cmp(&p[b]));
    let mut fp = neg;
    let mut miss = 0.;
    let mut best = f64::INFINITY;
    let mut thresholds = vec![];
    for i in 0..ids.len() - 1 {
        let j = ids[i];
        fp -= 1. - y[j];
        miss += y[j];
        let next = p[ids[i + 1]];
        if p[j] == next {
            continue;
        }
        let distance = (miss / pos).powi(2) + (fp / neg).powi(2);
        if distance < best - 1e-14 {
            best = distance;
            thresholds.clear();
        }
        if (distance - best).abs() < 1e-14 {
            thresholds.push((p[j] + next) * 0.5);
        }
    }
    Ok(if thresholds.is_empty() {
        0.5
    } else {
        thresholds[thresholds.len() / 2]
    })
}
pub type Pair<'a> = (&'a [f64], &'a [f64]);
pub fn rank_binary(
    cal: Pair<'_>,
    val: Option<Pair<'_>>,
    ext: Option<Pair<'_>>,
) -> Result<Ranking, String> {
    let predicted = quantized(cal.1);
    let auc_threshold = roc_cutoff(cal.0, &predicted)?;
    let (tss_threshold, _) = evaluation::optimal_tss(cal.0, &predicted, 100)?;
    let score = |pair: Pair<'_>, cut: f64, auc: bool| -> Result<f64, String> {
        if pair.0.len() != pair.1.len()
            || pair.0.is_empty()
            || !pair.0.contains(&1.)
            || !pair.0.contains(&0.)
            || pair.0.iter().any(|&x| x != 0. && x != 1.)
            || pair.1.iter().any(|x| !(0. ..=1.).contains(x))
        {
            return Err("SDMFLOW_INVALID_BINARY".into());
        }
        let stats = crate::model_trait::compute_metrics(pair.0, &quantized(pair.1), cut);
        Ok(rounded(if auc { stats.auc } else { stats.tss }))
    };
    let selection = |cutoff: f64, auc: bool| -> Result<Selection, String> {
        Ok(Selection {
            cutoff,
            calibration: score(cal, cutoff, auc)?,
            validation: val.map(|v| score(v, cutoff, auc)).transpose()?,
            evaluation: ext.map(|v| score(v, cutoff, auc)).transpose()?,
        })
    };
    Ok(Ranking {
        auc: Some(selection(auc_threshold, true)?),
        tss: Some(selection(tss_threshold, false)?),
    })
}

pub fn reference_weights(
    scores: &[f64],
    eligible: &[bool],
    decay: Option<f64>,
) -> Result<Vec<f64>, String> {
    if scores.is_empty()
        || scores.len() != eligible.len()
        || scores.iter().any(|s| !s.is_finite())
        || decay.is_some_and(|v| !v.is_finite() || v <= 0.)
    {
        return Err("SDMFLOW_INVALID_WEIGHT_RULE".into());
    }
    // The diagnostic follows BIOMOD_EnsembleModeling: quantize scores
    // before ranking, award each tied positive group the mean of its powers,
    // then round once more before and after normalization. No second
    // normalization of the displayed coefficients is performed.
    let mut weights: Vec<_> = scores
        .iter()
        .zip(eligible)
        .map(|(&score, &ok)| if ok { rounded(score.max(0.)) } else { 0. })
        .collect();
    if let Some(ratio) = decay {
        let mut order: Vec<_> = (0..weights.len()).filter(|&i| weights[i] > 0.).collect();
        order.sort_by(|&a, &b| weights[b].total_cmp(&weights[a]));
        let mut start = 0;
        while start < order.len() {
            let mut end = start + 1;
            while end < order.len() && weights[order[end]] == weights[order[start]] {
                end += 1;
            }
            let average = (start..end)
                .map(|rank| ratio.powf((order.len() - rank) as f64) / (end - start) as f64)
                .sum::<f64>();
            if !average.is_finite() {
                // The historical computation is undefined after overflow.
                return Ok(Vec::new());
            }
            for &i in &order[start..end] {
                weights[i] = rounded(average);
            }
            start = end;
        }
    }
    let total = weights.iter().sum::<f64>();
    if total <= 0. || !total.is_finite() {
        return Ok(Vec::new());
    }
    for x in &mut weights {
        *x = rounded(*x / total);
    }
    Ok(weights)
}

/// 计算用权重不舍入。衰减按评分降序排列，并列成员平分其占用名次的权重。
pub fn normalized_weights(
    scores: &[f64],
    eligible: &[bool],
    decay: Option<f64>,
) -> Result<Vec<f64>, String> {
    if scores.len() != eligible.len()
        || scores.iter().any(|s| !s.is_finite() || *s < 0.)
        || decay.is_some_and(|d| !d.is_finite() || d <= 0.)
    {
        return Err("SDMFLOW_INVALID_WEIGHT_RULE".into());
    }
    let mut out = vec![0.; scores.len()];
    let mut ids: Vec<_> = (0..scores.len())
        .filter(|&i| eligible[i] && scores[i] > 0.)
        .collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    ids.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    let max = scores[ids[0]];
    if let Some(ratio) = decay {
        let mut i = 0;
        while i < ids.len() {
            let mut end = i + 1;
            while end < ids.len() && scores[ids[i]] == scores[ids[end]] {
                end += 1;
            }
            // Divide powers by the largest unrounded coefficient first.
            // Below one that anchor is the last, not the first, positive rank.
            let anchor = if ratio < 1. { ids.len() - 1 } else { 0 };
            let shared = (i..end)
                .map(|j| ratio.powi(anchor as i32 - j as i32))
                .sum::<f64>()
                / (end - i) as f64;
            for &id in &ids[i..end] {
                out[id] = shared;
            }
            i = end;
        }
    } else {
        for i in ids {
            out[i] = scores[i] / max;
        }
    }
    let sum = out.iter().sum::<f64>();
    for x in &mut out {
        *x /= sum;
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roc_uses_training_midpoints_and_labels_only() {
        let y = [1., 1., 1., 0., 0., 0.];
        let p = [0.88, 0.82, 0.42, 0.18, 0.41, 0.09];
        let first = rank_binary((&y, &p), Some((&y, &p)), None)
            .unwrap()
            .auc
            .unwrap();
        let second = rank_binary((&y, &p), Some((&[0., 0., 0., 1., 1., 1.], &p)), None)
            .unwrap()
            .auc
            .unwrap();
        assert_eq!(first.cutoff, second.cutoff);
        assert!((first.cutoff - 0.415).abs() < 1e-12);
        assert_eq!(first.validation, Some(1.));
        assert_eq!(second.validation, Some(0.));
        assert!(roc_cutoff(&[1.], &[0.]).is_err());
    }
    #[test]
    fn half_thousandths_keep_the_reference_representation() {
        assert_eq!(
            [0.8625, 0.8615, 0.8545, 0.7555, 0.1125, 0.9995, 0.0035, -0.8625].map(rounded),
            [0.863, 0.862, 0.855, 0.755, 0.112, 1., 0.004, -0.863]
        );
    }
    #[test]
    fn proportional_weights_follow_published_projection_precision() {
        let v = reference_weights(
            &[0.940, 0.944, 0.953, 0.948, 0.939, 0.86],
            &[true, true, true, true, true, false],
            None,
        )
        .unwrap();
        assert_eq!(v, [0.199, 0.2, 0.202, 0.201, 0.199, 0.]);
        assert!(reference_weights(&[0.8], &[false], None)
            .unwrap()
            .is_empty());
        assert!(reference_weights(&[0.8], &[], None).is_err());
    }
}

#[cfg(test)]
mod real_weight_tests {
    #[test]
    fn tied_positions_share_their_mass_and_zero_mass_is_excluded() {
        let w = super::normalized_weights(&[0.9, 0.9, 0.3, 0.], &[true; 4], Some(2.)).unwrap();
        assert_eq!(w, [3. / 7., 3. / 7., 1. / 7., 0.]);
        let w = super::normalized_weights(&[1.; 6], &[true; 6], None).unwrap();
        assert!((w.iter().sum::<f64>() - 1.).abs() < 1e-12);
    }
}
