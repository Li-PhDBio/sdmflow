//! Thresholds for rank statistics from biomod2's ROC / PRG / Boyce branches.
use super::Stat;
use crate::evaluation::{correlation, milli, rank};

pub(super) fn auc(metric: &str, y: &[f64], x: &[f64]) -> Stat {
    let mut order: Vec<_> = (0..x.len()).collect();
    order.sort_unstable_by(|&a, &b| x[a].total_cmp(&x[b]));
    let pos = y.iter().sum::<f64>();
    let neg = y.len() as f64 - pos;
    if metric == "AUCroc" {
        roc(&order, y, x, pos, neg)
    } else {
        prg(&order, y, x, pos, neg)
    }
}

fn roc(order: &[usize], y: &[f64], x: &[f64], pos: f64, neg: f64) -> Stat {
    let area = crate::model_trait::compute_metrics(y, x, 0.5).auc;
    let mut result = Stat::new("AUCroc", Some(area));
    // pROC returns the first closest point, including the -Inf endpoint.
    result.sensitivity = Some(100.);
    result.specificity = Some(0.);
    result.status = "negative_infinite_cutoff".into();
    let mut best = 10000.;
    let mut missed = 0.;
    for (j, pair) in order.windows(2).enumerate() {
        missed += y[pair[0]];
        let (low, high) = (x[pair[0]], x[pair[1]]);
        if low == high {
            continue;
        }
        let sens = (pos - missed) / pos * 100.;
        let spec = ((j + 1) as f64 - missed) / neg * 100.;
        let distance = (100. - sens).powi(2) + (100. - spec).powi(2);
        if distance < best {
            best = distance;
            let mid = low.midpoint(high);
            result.cutoff = Some(if mid == low { high } else { mid });
            result.sensitivity = Some(sens);
            result.specificity = Some(spec);
            result.status = "ok".into();
        }
    }
    result
}

#[derive(Clone, Copy)]
struct Gain {
    tp: f64,
    fp: f64,
    cut: f64,
    recall: f64,
    precision: f64,
}
impl Gain {
    fn new(tp: f64, fp: f64, cut: f64, pos: f64, neg: f64) -> Self {
        let recall = 1. - pos * (pos - tp) / (neg * tp);
        let precision = 1. - pos * fp / (neg * tp);
        Self {
            tp,
            fp,
            cut,
            recall,
            precision,
        }
    }
    fn distance(self) -> f64 {
        ((1. - self.recall).powi(2) + (1. - self.precision).powi(2)).sqrt()
    }
    fn at(self, end: Self, alpha: f64, pos: f64, neg: f64) -> Self {
        let mix = |a: f64, b: f64| a + alpha * (b - a);
        Self::new(
            mix(self.tp, end.tp),
            mix(self.fp, end.fp),
            mix(self.cut, end.cut),
            pos,
            neg,
        )
    }
}

// The zero-gain crossings are candidates for the closest point as well
// as integration boundaries. Process a single segment at a time.
fn prg(order: &[usize], y: &[f64], x: &[f64], pos: f64, neg: f64) -> Stat {
    let mut start = Gain::new(0., 0., f64::INFINITY, pos, neg);
    let mut best = None;
    let mut distance = f64::INFINITY;
    let mut area = 0.;
    let mut add = |a: Gain, b: Gain| {
        if a.recall >= 0. {
            area += (b.recall - a.recall) * (a.precision + b.precision) / 2.;
        }
        let d = b.distance();
        if d < distance {
            distance = d;
            best = Some(b);
        }
    };
    let mut i = order.len();
    while i > 0 {
        let cut = x[order[i - 1]];
        let (mut tp, mut fp) = (start.tp, start.fp);
        while i > 0 && x[order[i - 1]] == cut {
            i -= 1;
            tp += y[order[i]];
            fp += 1. - y[order[i]];
        }
        let end = Gain::new(tp, fp, cut, pos, neg);
        if start.recall < 0. && end.recall > 0. {
            let alpha = (pos * pos / (pos + neg) - start.tp) / (tp - start.tp);
            let mut point = start.at(end, alpha, pos, neg);
            point.recall = 0.;
            add(start, point);
            start = point;
        }
        if start.recall >= 0. && start.precision * end.precision < 0. {
            let t = -start.precision / (end.precision - start.precision);
            let r = start.recall + t * (end.recall - start.recall);
            let alpha = if tp > start.tp {
                (pos * pos / (pos + neg - neg * r) - start.tp) / (tp - start.tp)
            } else {
                (neg / pos * start.tp - start.fp) / (fp - start.fp)
            };
            let mut point = start.at(end, alpha, pos, neg);
            point.precision = 0.;
            add(start, point);
            start = point;
        }
        add(start, end);
        start = end;
    }
    let mut result = Stat::new("AUCprg", Some(area));
    if let Some(p) = best {
        result.cutoff = p.cut.is_finite().then_some(p.cut);
        result.sensitivity = Some(p.tp / pos * 100.);
        result.specificity = Some((neg - p.fp) / neg * 100.);
    }
    result
}

pub(super) fn boyce(fit: &[f64], positive: &[f64]) -> Stat {
    let mut values = fit.to_vec();
    values.sort_unstable_by(f64::total_cmp);
    let (lo, hi) = (values[0], values[values.len() - 1]);
    let width = (hi - lo) / 10.;
    if width <= 0. {
        return Stat::missing("BOYCE", "undefined");
    }
    let step = (hi - lo - width) / 100.;
    let mut ratios = vec![];
    let mut cutoff = None;
    for j in 0..=100 {
        // The final closed interval is displaced by one input unit in biomod2.
        let shift = f64::from(j == 100);
        let low = (lo + j as f64 * step).min(hi - width) + shift;
        let high = low + width;
        let n = |a: &[f64]| {
            (a.partition_point(|&v| v <= high) - a.partition_point(|&v| v < low)) as f64
        };
        let expected = n(&values) / values.len() as f64;
        if expected == 0. {
            continue;
        }
        let ratio =
            (n(positive) / positive.len() as f64 / expected * 1e10).round_ties_even() / 1e10;
        if ratio < 1. {
            let center = low.midpoint(high) - shift;
            cutoff = Some(if hi > 1. {
                center.round_ties_even()
            } else {
                milli(center)
            });
        }
        if ratios.last() != Some(&ratio) {
            ratios.push(ratio);
        }
    }
    if ratios.last() == Some(&1.) {
        ratios.pop();
    }
    let index: Vec<_> = (0..ratios.len()).map(|i| i as f64).collect();
    let mut stat = Stat::new("BOYCE", correlation(&index, &rank(&ratios)).map(milli));
    stat.cutoff = cutoff;
    stat
}
