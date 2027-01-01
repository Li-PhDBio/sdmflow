use super::{curves, Contingency, Operation, Request, Result, Stat};
use crate::evaluation;

pub(super) const SIMPLE: &[&str] = &[
    "POD", "FAR", "POFD", "SR", "ACCURACY", "BIAS", "TSS", "KAPPA", "OR", "ORSS", "CSI", "ETS",
];
pub(super) fn handles(key: &str) -> bool {
    SIMPLE.contains(&key) || matches!(key, "AUCroc" | "AUCprg" | "MPA" | "BOYCE")
}

impl Contingency {
    pub(super) fn total(&self) -> Result<usize> {
        let n = [self.tp, self.tn, self.fp, self.fn_]
            .into_iter()
            .try_fold(0usize, usize::checked_add);
        n.filter(|&v| v > 0 && (v as u64) <= 9_007_199_254_740_991)
            .ok_or_else(|| "SDMFLOW_STATS_COUNT: 混淆矩阵计数为空或超出精度".into())
    }

    fn score(self, key: &str) -> f64 {
        let (tp, tn, fp, miss) = (
            self.tp as f64,
            self.tn as f64,
            self.fp as f64,
            self.fn_ as f64,
        );
        let (yes, no) = (tp + miss, tn + fp);
        let (called, n) = (tp + fp, yes + no);
        match key {
            "POD" => tp / yes,
            "POFD" => fp / no,
            "FAR" => fp / called,
            "SR" => tp / called,
            "ACCURACY" => (tp + tn) / n,
            "BIAS" => called / yes,
            "TSS" => tp / yes + tn / no - 1.,
            "KAPPA" => {
                let observed = (tp + tn) * (1. / n);
                let expected = (1. / n).powi(2) * (called * yes + (tn + miss) * no);
                (observed - expected) / (1. - expected)
            }
            "OR" => tp * tn / (miss * fp),
            "ORSS" => (tp * tn - miss * fp) / (tp * tn + miss * fp),
            "CSI" => tp / (yes + fp),
            "ETS" => {
                let random = yes * called / n;
                (tp - random) / (yes + fp - random)
            }
            _ => f64::NAN,
        }
    }
    fn rates(&self, s: &mut Stat) {
        let (a, b) = (self.tp + self.fn_, self.tn + self.fp);
        s.sensitivity = (a > 0).then(|| self.tp as f64 / a as f64 * 100.);
        s.specificity = (b > 0).then(|| self.tn as f64 / b as f64 * 100.);
    }
    pub(super) fn report(&self, key: &str, cut: Option<f64>) -> Stat {
        let mut s = Stat::new(key, Some(self.score(key)));
        s.cutoff = cut;
        self.rates(&mut s);
        s
    }
}

struct Samples {
    positive: Vec<f64>,
    negative: Vec<f64>,
}

impl Samples {
    fn new(y: &[f64], x: &[f64]) -> Result<Self> {
        let mut positive = vec![];
        let mut negative = vec![];
        for (&label, &v) in y.iter().zip(x) {
            if !(0. ..=1000.).contains(&v) {
                return Err("SDMFLOW_STATS_SCALE: 二元预测值应在 0..1 或 0..1000".into());
            }
            match label {
                0. => negative.push(v),
                1. => positive.push(v),
                _ => return Err("SDMFLOW_STATS_BINARY: 二元观测值只能为 0 或 1".into()),
            }
        }
        positive.sort_unstable_by(f64::total_cmp);
        negative.sort_unstable_by(f64::total_cmp);
        Ok(Self { positive, negative })
    }
    fn at(&self, t: f64, strict: bool) -> Contingency {
        let lower = |v: &[f64]| v.partition_point(|&x| if strict { x <= t } else { x < t });
        let (miss, tn) = (lower(&self.positive), lower(&self.negative));
        Contingency {
            tp: self.positive.len() - miss,
            fn_: miss,
            tn,
            fp: self.negative.len() - tn,
        }
    }

    fn optimize(&self, key: &str, cuts: &[f64]) -> Stat {
        let goal = match key {
            "POFD" | "FAR" => 0.,
            "OR" => 1_000_000.,
            _ => 1.,
        };
        let mut best = f64::NEG_INFINITY;
        let mut ties = vec![];
        for &cut in cuts {
            let raw = self.at(cut, false).score(key);
            let score = 1. - (goal - raw).abs();
            if score > best {
                best = score;
                ties.clear();
            }
            if score == best {
                ties.push(cut);
            }
        }
        if ties.is_empty() {
            return Stat::missing(key, "undefined");
        }
        ties.sort_unstable_by(f64::total_cmp);
        let cut = evaluation::quantile(&ties, 0.5);
        let mut out = Stat::new(key, Some(best));
        out.cutoff = Some(cut);
        out.raw_stat = Some(self.at(cut, false).score(key)).filter(|v| v.is_finite());
        out
    }

    fn evaluate(&self, key: &str, cuts: &[f64], req: &Request, x: &[f64], y: &[f64]) -> Stat {
        if req.operation == Operation::CalculateStatBin {
            return self.at(cuts[0], false).report(key, Some(cuts[0]));
        }
        if self.positive.is_empty() || (self.negative.is_empty() && !matches!(key, "MPA" | "BOYCE"))
        {
            return Stat::missing(key, "single_class");
        }
        let mut out = match key {
            "AUCroc" | "AUCprg" => return curves::auc(key, y, x),
            "MPA" => {
                let q = evaluation::quantile(&self.positive, 1. - req.mpa_perc);
                let mut out = Stat::missing("MPA", "cutoff_only");
                out.cutoff = Some(evaluation::milli(q));
                out
            }
            "BOYCE" => curves::boyce(x, &self.positive),
            _ => self.optimize(key, cuts),
        };
        // The selection table uses >=. PresenceAbsence::cmx reports > at
        // nonzero cutoffs, so these percentages need not recreate best.stat.
        if let Some(cut) = out.cutoff.filter(|&c| c <= 1000.) {
            self.at(cut, cut != 0.).rates(&mut out);
        }
        out
    }
}

fn candidates(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    let upper = if hi > 1. { 1000. } else { 1. };
    if lo == hi {
        return vec![
            (lo / 2.).round_ties_even(),
            ((hi + upper) / 2.).round_ties_even(),
        ];
    }
    let step = (hi - lo) / (n.max(2) - 1) as f64;
    let round = |v: f64| {
        if upper == 1. {
            evaluation::milli(v)
        } else {
            v.round_ties_even()
        }
    };
    let mut grid: Vec<_> = (0..n.saturating_sub(1))
        .map(|i| round(lo + step * i as f64))
        .collect();
    if n == 1 {
        grid.push(round(lo));
    }
    grid.push(round(hi));
    grid.dedup();
    if grid.len() < 3 {
        grid.insert(0, lo / 2.);
        grid.push((upper + hi) / 2.);
        for v in &mut grid {
            *v = v.round_ties_even();
        }
    }
    grid
}

pub(super) fn calculate(
    req: &Request,
    keys: &[&str],
    y: &[f64],
    x: &[f64],
    warnings: &mut Vec<String>,
) -> Result<Vec<Stat>> {
    let sample = Samples::new(y, x)?;
    let (lo, hi) = x
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
    if lo == hi || sample.negative.is_empty() || sample.positive.is_empty() {
        warnings.push("观测或预测仅有一个取值，部分指标可能无定义。".into());
    }
    if req.boyce_bg_env.is_some() {
        warnings
            .push("biomod2 4.3-4-9 仅检查 boyce.bg.env，BOYCE 以有效 fit 全体为可用环境。".into());
    }
    let cuts = if let Some(t) = req.thresholds() {
        if t.iter().any(|&c| c < 0.) {
            return Err("SDMFLOW_STATS_THRESHOLD: 二元评分阈值不能为负数".into());
        }
        t.to_vec()
    } else if req.operation == Operation::CalculateStatBin {
        vec![if hi > 1. { 500. } else { 0.5 }]
    } else {
        candidates(lo, hi, req.nb_thresh)
    };
    Ok(keys
        .iter()
        .filter(|k| handles(k))
        .map(|&k| sample.evaluate(k, &cuts, req, x, y))
        .collect())
}

// bm_Tuning scores predict.glm() on the link scale. Preserve its negative
// values when counting hits, while the regular search starts at scale zero.
pub(crate) fn glm_link_tss(y: &[f64], link: &[f64]) -> Result<f64> {
    let mut pos = vec![];
    let mut neg = vec![];
    for (&label, &value) in y.iter().zip(link) {
        if label == 1. {
            pos.push(value)
        } else {
            neg.push(value)
        }
    }
    if pos.is_empty() || neg.is_empty() || y.len() != link.len() {
        return Err("SDMFLOW_GLM_FORMULA_LABELS".into());
    }
    pos.sort_unstable_by(f64::total_cmp);
    neg.sort_unstable_by(f64::total_cmp);
    let lo = pos[0].min(neg[0]);
    let hi = pos[pos.len() - 1].max(neg[neg.len() - 1]);
    let grid = if lo == hi {
        candidates(lo, hi, 100)
    } else {
        candidates(lo.max(0.), hi.min(1000.), 100)
    };
    let score = Samples {
        positive: pos,
        negative: neg,
    }
    .optimize("TSS", &grid);
    if score.cutoff.is_some_and(|t| t < 0.) {
        return Err("SDMFLOW_GLM_FORMULA_THRESHOLD: 连接尺度上最优阈值为负".into());
    }
    score
        .best_stat
        .ok_or_else(|| "SDMFLOW_GLM_FORMULA_SCORE".into())
}
