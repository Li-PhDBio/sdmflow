use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Measures = BTreeMap<String, Option<f64>>;
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scores {
    pub cutoff: f64,
    pub raw: Measures,
    pub biomod: Measures,
    pub mpa_cutoff: f64,
}

fn divided(a: f64, b: f64) -> Option<f64> {
    let result = a / b;
    result.is_finite().then_some(result)
}
fn pairs(y: &[f64], p: &[f64]) -> Result<()> {
    if y.is_empty() || y.len() != p.len() || y.iter().chain(p).any(|s| !s.is_finite()) {
        return Err("SDMFLOW_INVALID_PAIR".into());
    }
    Ok(())
}
fn check(y: &[f64], p: &[f64]) -> Result<()> {
    pairs(y, p)?;
    if y.iter().any(|&v| v != 0. && v != 1.) || p.iter().any(|x| !(0. ..=1.).contains(x)) {
        return Err("SDMFLOW_INVALID_BINARY".into());
    }
    if !y.contains(&0.) || !y.contains(&1.) {
        return Err("SDMFLOW_SINGLE_CLASS".into());
    }
    Ok(())
}

pub fn threshold(score: f64, cut: f64, filter: bool) -> f64 {
    if score < cut {
        0.
    } else if filter {
        score
    } else {
        1.
    }
}

pub fn quantile(sorted: &[f64], q: f64) -> f64 {
    let pos = (sorted.len() - 1) as f64 * q;
    let t = pos.fract();
    sorted[pos.floor() as usize] * (1. - t) + sorted[pos.ceil() as usize] * t
}

pub(crate) fn rank(values: &[f64]) -> Vec<f64> {
    let mut ids: Vec<_> = (0..values.len()).collect();
    ids.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut dst = vec![0.; ids.len()];
    let mut i = 0;
    while i < ids.len() {
        let mut end = i + 1;
        while end < ids.len() && values[ids[i]] == values[ids[end]] {
            end += 1;
        }
        for &j in &ids[i..end] {
            dst[j] = (i + end - 1) as f64 / 2.;
        }
        i = end;
    }
    dst
}
pub fn correlation(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() != y.len() || x.len() < 2 {
        return None;
    }
    let mx = x.iter().sum::<f64>() / x.len() as f64;
    let my = y.iter().sum::<f64>() / y.len() as f64;
    let (mut xx, mut yy, mut xy) = (0., 0., 0.);
    for (&a, &b) in x.iter().zip(y) {
        xx += (a - mx).powi(2);
        yy += (b - my).powi(2);
        xy += (a - mx) * (b - my);
    }
    divided(xy, (xx * yy).sqrt()).map(|c| c.clamp(-1., 1.))
}

fn boyce_result(available: &[f64], observed: &[f64]) -> (Option<f64>, Option<f64>) {
    if available.is_empty()
        || observed.is_empty()
        || available.iter().chain(observed).any(|x| !x.is_finite())
    {
        return (None, None);
    }
    let mut a = available.to_vec();
    let mut b = observed.to_vec();
    a.sort_unstable_by(f64::total_cmp);
    b.sort_unstable_by(f64::total_cmp);
    let min = a[0];
    let width = (a[a.len() - 1] - min) / 10.;
    if width <= 0. {
        return (None, None);
    }
    let mut ratio = vec![];
    let mut cutoff = None;
    for index in 0..100 {
        let lo = min + width * 9. * index as f64 / 100.;
        let hi = lo + width;
        let count = |v: &[f64]| v.partition_point(|&x| x < hi) - v.partition_point(|&x| x < lo);
        let n = count(&a);
        if n == 0 {
            continue;
        }
        let v = count(&b) as f64 / n as f64;
        if v < b.len() as f64 / a.len() as f64 {
            cutoff = Some(((lo + width / 2.) * 1000.).round_ties_even() / 1000.);
        }
        if ratio.last() != Some(&v) {
            ratio.push(v)
        }
    }
    if ratio.len() < 3 {
        return (None, cutoff);
    }
    let index = (0..ratio.len()).map(|i| i as f64).collect::<Vec<_>>();
    (
        correlation(&index, &rank(&ratio)).map(|v| (v * 1000.).round_ties_even() / 1000.),
        cutoff,
    )
}
pub fn boyce(available: &[f64], observed: &[f64]) -> Option<f64> {
    boyce_result(available, observed).0
}

fn pr_gain(y: &[f64], p: &[f64]) -> (Option<f64>, Option<f64>) {
    let mut ids: Vec<_> = (0..y.len()).collect();
    ids.sort_by(|&a, &b| p[b].total_cmp(&p[a]));
    let pos = y.iter().sum::<f64>();
    let ratio = pos / (y.len() as f64 - pos);
    let cross = ratio * pos / (1. + ratio);
    let mut tp = 0.;
    let mut fp = 0.;
    let mut area = 0.;
    let mut at = 0;
    let mut best = f64::INFINITY;
    let mut cutoff = None;
    while at < ids.len() {
        let start = at;
        let (old_t, old_f) = (tp, fp);
        while at < ids.len() && p[ids[at]] == p[ids[start]] {
            tp += y[ids[at]];
            fp += 1. - y[ids[at]];
            at += 1;
        }
        if tp > 0. {
            let distance = ((pos - tp).powi(2) + fp * fp) / (tp * tp);
            if distance < best {
                best = distance;
                cutoff = Some(p[ids[start]])
            }
        }
        if tp <= cross || tp == old_t {
            continue;
        }
        let a = old_t.max(cross);
        let b = old_f + (a - old_t) * (fp - old_f) / (tp - old_t);
        let delta = ratio * pos * (1. / a - 1. / tp);
        area += delta * (2. - ratio * (b / a + fp / tp)) / 2.;
    }
    (area.is_finite().then_some(area), cutoff)
}

pub fn binary(y: &[f64], p: &[f64], cutoff: f64) -> Result<Scores> {
    check(y, p)?;
    if !(0. ..=1.).contains(&cutoff) {
        return Err("SDMFLOW_BAD_THRESHOLD".into());
    }
    let mut observed = Vec::new();
    let (mut tp, mut tn, mut fp, mut miss) = (0., 0., 0., 0.);
    for (&label, &score) in y.iter().zip(p) {
        if label == 1. {
            observed.push(score)
        }
        match (label == 1., score >= cutoff) {
            (true, true) => tp += 1.,
            (true, false) => miss += 1.,
            (false, true) => fp += 1.,
            (false, false) => tn += 1.,
        }
    }
    observed.sort_by(f64::total_cmp);
    let n = y.len() as f64;
    let hit_chance = (tp + fp) * (tp + miss) / n;
    let basic = crate::model_trait::compute_metrics(y, p, cutoff);
    let raw: Measures = [
        ("AUCroc", Some(basic.auc)),
        ("AUCprg", pr_gain(y, p).0),
        ("TSS", Some(basic.tss)),
        ("KAPPA", Some(basic.kappa)),
        ("ACCURACY", Some(basic.accuracy)),
        ("POD", Some(basic.sensitivity)),
        ("POFD", divided(fp, fp + tn)),
        ("FAR", divided(fp, tp + fp)),
        ("SR", divided(tp, tp + fp)),
        ("BIAS", divided(tp + fp, tp + miss)),
        ("CSI", divided(tp, tp + fp + miss)),
        ("ETS", divided(tp - hit_chance, tp + fp + miss - hit_chance)),
        ("OR", divided(tp * tn, fp * miss)),
        ("ORSS", divided(tp * tn - fp * miss, tp * tn + fp * miss)),
        ("BOYCE", boyce(p, &observed)),
        ("MPA", None),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v))
    .collect();
    let mut biomod = raw.clone();
    for (key, ideal) in [("POFD", 0.), ("FAR", 0.), ("BIAS", 1.), ("OR", 1e6)] {
        biomod.insert(key.into(), raw[key].map(|s| 1. - (s - ideal).abs()));
    }
    Ok(Scores {
        cutoff,
        raw,
        biomod,
        mpa_cutoff: (quantile(&observed, 0.1) * 1000.).round_ties_even() / 1000.,
    })
}

pub(crate) fn milli(value: f64) -> f64 {
    let scaled = value * 1000.;
    let a = scaled.floor() / 1000.;
    let b = scaled.ceil() / 1000.;
    match (value - a).total_cmp(&(b - value)) {
        std::cmp::Ordering::Less => a,
        std::cmp::Ordering::Greater => b,
        std::cmp::Ordering::Equal => scaled.round_ties_even() / 1000.,
    }
}

pub fn optimal_tss(y: &[f64], p: &[f64], steps: usize) -> Result<(f64, f64)> {
    check(y, p)?;
    if !(2..=100000).contains(&steps) {
        return Err("SDMFLOW_BAD_STEPS".into());
    }
    let mut a = Vec::new();
    let mut b = Vec::new();
    for (&t, &s) in y.iter().zip(p) {
        if t == 1. {
            a.push(s)
        } else {
            b.push(s)
        }
    }
    a.sort_by(f64::total_cmp);
    b.sort_by(f64::total_cmp);
    let min = a[0].min(b[0]);
    let max = a[a.len() - 1].max(b[b.len() - 1]);
    let mut best = f64::NEG_INFINITY;
    let mut ties = Vec::new();
    for i in 0..steps {
        let t = if min == max {
            0.5
        } else {
            milli(if i + 1 == steps {
                max
            } else {
                min + (max - min) * i as f64 / (steps - 1) as f64
            })
        };
        let score = b.partition_point(|&s| s < t) as f64 / b.len() as f64
            - a.partition_point(|&s| s < t) as f64 / a.len() as f64;
        if score > best + 1e-12 {
            best = score;
            ties.clear()
        }
        if (score - best).abs() < 1e-12 && ties.last() != Some(&t) {
            ties.push(t)
        }
    }
    let middle = quantile(&ties, 0.5);
    let score = b.partition_point(|&s| s < middle) as f64 / b.len() as f64
        - a.partition_point(|&s| s < middle) as f64 / a.len() as f64;
    let chosen = if (score - best).abs() < 1e-12 {
        middle
    } else {
        ties[ties.len() / 2]
    };
    Ok((chosen, best))
}

pub fn numeric(y: &[f64], p: &[f64], k: usize) -> Result<Measures> {
    pairs(y, p)?;
    let n = y.len();
    let mut sum = 0.;
    let mut sq = 0.;
    let mut max = 0f64;
    for (&a, &b) in y.iter().zip(p) {
        sum += (a - b).abs();
        sq += (a - b).powi(2);
        max = max.max((a - b).abs());
    }
    let mse = sq / n as f64;
    let r2 = correlation(y, p).map(|r| r * r);
    let adj = r2.and_then(|r| {
        if k < n - 1 {
            Some(1. - (1. - r) * (n - 1) as f64 / (n - 1 - k) as f64)
        } else {
            None
        }
    });
    Ok([
        ("MSE", Some(mse)),
        ("RMSE", Some(mse.sqrt())),
        ("MAE", Some(sum / n as f64)),
        ("Max_error", Some(max)),
        ("Rsquared", r2),
        ("Rsquared_aj", adj),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v))
    .collect())
}

pub fn classes(y: &[usize], p: &[usize], k: usize) -> Result<Measures> {
    if y.len() != p.len()
        || y.is_empty()
        || !(2..=65536).contains(&k)
        || y.iter().chain(p).any(|&i| i >= k)
    {
        return Err("SDMFLOW_INVALID_CLASSES".into());
    }
    let mut actual = vec![0.; k];
    let mut predicted = actual.clone();
    let mut correct = actual.clone();
    for (&a, &b) in y.iter().zip(p) {
        actual[a] += 1.;
        predicted[b] += 1.;
        if a == b {
            correct[a] += 1.;
        }
    }
    let mean = |v: &[f64]| -> Option<f64> {
        // Retain all declared factor levels, including levels with no predictions.
        let sum = v
            .iter()
            .zip(&correct)
            .map(|(&a, &b)| divided(b, a).unwrap_or(0.))
            .sum();
        divided(sum, k as f64)
    };
    let precision = mean(&predicted);
    let recall = mean(&actual);
    let f1 = precision
        .zip(recall)
        .and_then(|(p, r)| divided(2. * p * r, p + r));
    Ok([
        (
            "Accuracy",
            Some(correct.iter().sum::<f64>() / y.len() as f64),
        ),
        ("Recall", recall),
        ("Precision", precision),
        ("F1", f1),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v))
    .collect())
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct Range {
    pub loss: u64,
    pub stable_abs: u64,
    pub stable_pres: u64,
    pub gain: u64,
}
impl Range {
    pub fn ordinal(&mut self, now: usize, next: usize) -> i8 {
        match next.cmp(&now) {
            std::cmp::Ordering::Less => self.observe(true, false),
            std::cmp::Ordering::Equal => self.observe(now != 0, now != 0),
            std::cmp::Ordering::Greater => self.observe(false, true),
        }
    }
    pub fn observe(&mut self, now: bool, next: bool) -> i8 {
        match (now, next) {
            (true, false) => {
                self.loss += 1;
                -2
            }
            (true, true) => {
                self.stable_pres += 1;
                -1
            }
            (false, false) => {
                self.stable_abs += 1;
                0
            }
            (false, true) => {
                self.gain += 1;
                1
            }
        }
    }
    pub fn report(&self) -> Measures {
        let current = (self.loss + self.stable_pres) as f64;
        let lost = self.loss as f64;
        let gained = self.gain as f64;
        [
            ("Loss", Some(lost)),
            ("Stable_Abs", Some(self.stable_abs as f64)),
            ("Stable_Pres", Some(self.stable_pres as f64)),
            ("Gain", Some(gained)),
            ("PercLoss", divided(lost * 100., current)),
            ("PercGain", divided(gained * 100., current)),
            (
                "SpeciesRangeChange",
                divided((gained - lost) * 100., current),
            ),
            ("CurrentRangeSize", Some(current)),
            ("FutureRangeSize.NoDisp", Some(self.stable_pres as f64)),
            (
                "FutureRangeSize.FullDisp",
                Some(self.stable_pres as f64 + gained),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v))
        .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Optimum {
    pub cutoff: Option<f64>,
    pub score: Option<f64>,
}

pub fn optimized(y: &[f64], p: &[f64], steps: usize) -> Result<BTreeMap<String, Optimum>> {
    optimize(y, p, steps, false)
}

/// 并列最优点可能位于互不相交的区间。实际投影只选取确实达到最优分数的候选。
pub fn projection_optima(y: &[f64], p: &[f64], steps: usize) -> Result<BTreeMap<String, Optimum>> {
    optimize(y, p, steps, true)
}
fn optimize(y: &[f64], p: &[f64], steps: usize, deploy: bool) -> Result<BTreeMap<String, Optimum>> {
    check(y, p)?;
    if !(2..=10000).contains(&steps) {
        return Err("SDMFLOW_BAD_STEPS".into());
    }
    let mut pos = vec![];
    let mut neg = vec![];
    for (&t, &v) in y.iter().zip(p) {
        if t == 1. {
            pos.push(v)
        } else {
            neg.push(v)
        }
    }
    pos.sort_unstable_by(f64::total_cmp);
    neg.sort_unstable_by(f64::total_cmp);
    let a = pos.len() as f64;
    let b = neg.len() as f64;
    let n = a + b;
    let low = pos[0].min(neg[0]);
    let high = pos[pos.len() - 1].max(neg[neg.len() - 1]);
    let candidates: Vec<_> = if low == high {
        vec![0., 1.]
    } else {
        (0..steps)
            .map(|i| {
                milli(if i + 1 == steps {
                    high
                } else {
                    low + (high - low) * i as f64 / (steps - 1) as f64
                })
            })
            .collect()
    };
    let mut opt = BTreeMap::<&str, (f64, Vec<f64>)>::new();
    for t in candidates {
        let miss = pos.partition_point(|&s| s < t) as f64;
        let tn = neg.partition_point(|&s| s < t) as f64;
        let tp = a - miss;
        let fp = b - tn;
        let accuracy = (tp + tn) / n;
        let expected = (a * (tp + fp) + b * (tn + miss)) / (n * n);
        let c = a * (tp + fp) / n;
        let values = [
            ("TSS", tp / a + tn / b - 1.),
            ("KAPPA", (accuracy - expected) / (1. - expected)),
            ("POD", tp / a),
            ("SR", tp / (tp + fp)),
            ("POFD", 1. - fp / b),
            ("FAR", 1. - fp / (tp + fp)),
            ("ACCURACY", accuracy),
            ("BIAS", 1. - (1. - (tp + fp) / a).abs()),
            ("CSI", tp / (tp + miss + fp)),
            ("ETS", (tp - c) / (tp + fp + miss - c)),
            ("OR", 1. - (1e6 - tp * tn / (fp * miss)).abs()),
            ("ORSS", (tp * tn - fp * miss) / (tp * tn + fp * miss)),
        ];
        for (key, value) in values {
            let (best, ties) = opt.entry(key).or_insert((f64::NEG_INFINITY, vec![]));
            if value.is_nan() {
                continue;
            }
            if value > *best {
                *best = value;
                ties.clear()
            }
            if value == *best {
                ties.push(t)
            }
        }
    }
    let mut report = BTreeMap::new();
    for (key, (best, thresholds)) in opt {
        // A constant classifier has zero kappa at either endpoint. Keep the first maximum.
        let cutoff = (!thresholds.is_empty()).then(|| {
            if key == "KAPPA" && low == high {
                thresholds[0]
            } else {
                let middle = quantile(&thresholds, 0.5);
                if deploy {
                    let i = thresholds.len() / 2;
                    let miss = pos.partition_point(|&s| s < middle);
                    let tn = neg.partition_point(|&s| s < middle);
                    if [thresholds[i], thresholds[i.saturating_sub(1)]]
                        .into_iter()
                        .any(|v| {
                            pos.partition_point(|&s| s < v) == miss
                                && neg.partition_point(|&s| s < v) == tn
                        })
                    {
                        middle
                    } else {
                        thresholds[(thresholds.len() - 1) / 2]
                    }
                } else {
                    middle
                }
            }
        });
        report.insert(
            key.to_string(),
            Optimum {
                cutoff,
                score: best.is_finite().then_some(best),
            },
        );
    }
    let auc = crate::model_trait::compute_metrics(y, p, 0.5).auc;
    let t = crate::selection::roc_cutoff(y, p)?;
    let roc_cut = if high == low || pos[pos.len() - 1] < neg[0] {
        None
    } else {
        Some(t)
    };
    let (pr, pr_cut) = pr_gain(y, p);
    let (index, idx_cut) = boyce_result(p, &pos);
    report.insert(
        "AUCroc".into(),
        Optimum {
            cutoff: roc_cut,
            score: Some(auc),
        },
    );
    report.insert(
        "AUCprg".into(),
        Optimum {
            cutoff: pr_cut,
            score: pr,
        },
    );
    report.insert(
        "BOYCE".into(),
        Optimum {
            cutoff: idx_cut,
            score: index,
        },
    );
    report.insert(
        "MPA".into(),
        Optimum {
            cutoff: Some((quantile(&pos, 0.1) * 1000.).round_ties_even() / 1000.),
            score: None,
        },
    );
    Ok(report)
}
