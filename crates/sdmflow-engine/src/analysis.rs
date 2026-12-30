//! Model-independent summaries used by the desktop and exported tables.
use crate::{evaluation, sampling::Sampler};

#[derive(Clone, Copy, Debug)]
pub struct Metric {
    pub key: &'static str,
    pub title: &'static str,
    pub target: f64,
    pub interpretation: &'static str,
}
const fn metric(
    key: &'static str,
    title: &'static str,
    target: f64,
    interpretation: &'static str,
) -> Metric {
    Metric {
        key,
        title,
        target,
        interpretation,
    }
}
const BINARY: &[Metric] = &[
    metric(
        "AUCroc",
        "ROC 曲线下面积",
        1.,
        "越高越好，比较正负样本的预测排序",
    ),
    metric("AUCprg", "精确率与召回率增益曲线下面积", 1., "越高越好"),
    metric("TSS", "真实技能统计量", 1., "敏感度加特异度减一，越高越好"),
    metric("KAPPA", "Kappa 一致性", 1., "扣除随机一致性，越高越好"),
    metric(
        "ACCURACY",
        "总体准确率",
        1.,
        "分类正确的比例，受样本类别占比影响",
    ),
    metric("POD", "命中率", 1., "实测出现中被正确识别的比例"),
    metric(
        "POFD",
        "假阳性率",
        0.,
        "实测缺失中被误判为出现的比例，越低越好",
    ),
    metric("FAR", "空报比", 0., "预测出现中误判的比例，越低越好"),
    metric("SR", "成功比", 1., "预测出现中正确的比例"),
    metric(
        "BIAS",
        "出现频率偏差比",
        1.,
        "越接近 1 越好，超过 1 表示预测出现次数偏多",
    ),
    metric(
        "CSI",
        "临界成功指数",
        1.,
        "命中数占命中、漏报及空报总数的比例",
    ),
    metric("ETS", "公平技巧评分", 1., "校正随机命中的成功指数"),
    metric(
        "OR",
        "优势比",
        1e6,
        "参考端用一百万作评分目标，原始比值没有此上界",
    ),
    metric("ORSS", "优势比技巧评分", 1., "由优势比转换，越高越好"),
    metric(
        "BOYCE",
        "Boyce 指数",
        1.,
        "比较出现点与可用环境的预测分布，越高越好",
    ),
    metric(
        "MPA",
        "最小预测面积对应阈值",
        1.,
        "参考目标仅用于查询。请读取 cutoff，评分列留空",
    ),
];
const NUMERIC: &[Metric] = &[
    metric("RMSE", "均方根误差", 0., "越低越好，与响应同单位"),
    metric("MAE", "平均绝对误差", 0., "越低越好，与响应同单位"),
    metric("MSE", "均方误差", 0., "越低越好，单位为响应单位的平方"),
    metric("Max_error", "最大绝对误差", 0., "最大单点偏差，越低越好"),
    metric(
        "Rsquared",
        "相关系数平方",
        1.,
        "越高越好，单独使用不能检验预测偏差",
    ),
    metric(
        "Rsquared_aj",
        "调整后的相关系数平方",
        1.,
        "考虑预测变量个数，样本太少时为空",
    ),
];
const CATEGORY: &[Metric] = &[
    metric("Accuracy", "分类准确率", 1., "分类正确的比例"),
    metric("F1", "F1 分数", 1., "宏平均精确率和召回率的调和平均"),
    metric("Recall", "召回率", 1., "分等级计算后取平均"),
    metric("Precision", "精确率", 1., "分等级计算后取平均"),
];
pub fn metrics(response: &str) -> Result<&'static [Metric], String> {
    match response {
        "presence" | "binary" => Ok(BINARY),
        "ordinal" | "multiclass" => Ok(CATEGORY),
        "abundance" | "count" | "relative" => Ok(NUMERIC),
        _ => Err("SDMFLOW_UNKNOWN_RESPONSE".into()),
    }
}

#[derive(Clone, Debug)]
pub struct Summary {
    pub count: usize,
    pub missing: usize,
    pub mean: Option<f64>,
    pub sd: Option<f64>,
    pub min: Option<f64>,
    pub q25: Option<f64>,
    pub median: Option<f64>,
    pub q75: Option<f64>,
    pub max: Option<f64>,
}
impl Summary {
    pub fn from_scores(scores: &[Option<f64>]) -> Result<Self, String> {
        let mut values = scores.iter().flatten().copied().collect::<Vec<_>>();
        if !values.iter().all(|v| v.is_finite()) {
            return Err("SDMFLOW_NONFINITE_STATISTIC".into());
        }
        values.sort_by(f64::total_cmp);
        let n = values.len();
        let mut mean = 0.;
        let mut ss = 0.;
        for (i, &v) in values.iter().enumerate() {
            let delta = v - mean;
            mean += delta / (i + 1) as f64;
            ss += delta * (v - mean);
        }
        if !mean.is_finite() || !ss.is_finite() {
            return Err("SDMFLOW_STATISTIC_RANGE".into());
        }
        let q = |p| (n > 0).then(|| evaluation::quantile(&values, p));
        Ok(Self {
            count: n,
            missing: scores.len() - n,
            mean: (n > 0).then_some(mean),
            sd: (n > 1).then(|| (ss.max(0.) / (n - 1) as f64).sqrt()),
            min: values.first().copied(),
            q25: q(0.25),
            median: q(0.5),
            q75: q(0.75),
            max: values.last().copied(),
        })
    }
}

pub fn shuffle(n: usize, seed: u64) -> Result<Vec<usize>, String> {
    if n == 0 || n > 250_000 {
        return Err("SDMFLOW_PERMUTATION_COUNT".into());
    }
    Ok(Sampler::new(seed).draw((0..n).collect(), n))
}

// Preserve undefined correlations explicitly; the reference substitutes a
// maximum importance for that case, which is not evidence of predictive power.
pub fn importance(
    reference: &[f64],
    randomized: &[f64],
    ordinal_or_class: bool,
) -> Result<Option<f64>, String> {
    if reference.len() != randomized.len()
        || reference.is_empty()
        || !reference.iter().chain(randomized).all(|v| v.is_finite())
    {
        return Err("SDMFLOW_IMPORTANCE_INPUT".into());
    }
    let corr = if ordinal_or_class {
        evaluation::correlation(&evaluation::rank(reference), &evaluation::rank(randomized))
    } else {
        evaluation::correlation(reference, randomized)
    };
    Ok(corr.map(|c| 1. - ((c * 1e6).round_ties_even() / 1e6).max(0.)))
}
