//! Input validation and response scales shared by both ENMeval Maxent backends.
use super::Result;
use crate::model_trait::TrainingData;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) type Levels = Vec<(usize, Vec<f64>)>;

/// Validated variable layout. Factor codes written to a Java SWD file are
/// one-based ranks, matching the ordered numeric levels in predicts::MaxEnt.
#[derive(Clone, Debug)]
pub struct EnmInput {
    pub(crate) limits: Vec<(f64, f64)>,
    pub(crate) levels: Levels,
}

impl EnmInput {
    pub fn new(data: &TrainingData, fc: &str, rm: f64, categorical: &[usize]) -> Result<Self> {
        let p = data.n_features();
        if fc.is_empty()
            || fc.len() > 5
            || !"LQHPT".chars().filter(|&c| fc.contains(c)).eq(fc.chars())
        {
            return Err("SDMFLOW_ENM_FC: 特征类请按 LQHPT 排列且不重复".into());
        }
        if !(rm > 0. && rm.is_finite()) {
            return Err("SDMFLOW_ENM_RM: 正则化倍数须为有限正数".into());
        }
        if !(1..=256).contains(&p)
            || data.n_samples() != data.features.len()
            || data
                .features
                .iter()
                .any(|row| row.len() != p || row.iter().any(|x| !x.is_finite()))
        {
            return Err("SDMFLOW_ENM_DATA: 训练行与变量须对齐，变量须为有限值".into());
        }
        let n = data.labels.iter().filter(|&&v| v == 1.).count();
        if n < 2 || data.n_samples() - n < 2 || data.labels.iter().any(|&v| v != 0. && v != 1.) {
            return Err(
                "SDMFLOW_ENM_LABELS: 至少需要两条存在记录和两条原始背景记录，标签为 1 和 0".into(),
            );
        }
        if let Some(w) = &data.weights {
            if w.len() != data.n_samples()
                || w.iter().any(|v| !v.is_finite() || *v <= 0. || *v != w[0])
            {
                return Err("SDMFLOW_ENM_WEIGHTS: ENMeval 训练不接受非等权输入".into());
            }
        }
        let factors: BTreeSet<_> = categorical.iter().copied().collect();
        if factors.len() != categorical.len() || factors.iter().any(|&i| i >= p) {
            return Err("SDMFLOW_ENM_FACTOR: 分类变量下标重复或越界".into());
        }
        let mut limits = vec![(f64::INFINITY, f64::NEG_INFINITY); p];
        for row in &data.features {
            for ((lo, hi), &x) in limits.iter_mut().zip(row) {
                *lo = lo.min(x);
                *hi = hi.max(x);
            }
        }
        if limits
            .iter()
            .any(|&(lo, hi)| lo >= hi || !(hi - lo).is_finite())
        {
            return Err("SDMFLOW_CONSTANT_FEATURE: 训练变量恒定或范围非有限".into());
        }
        let mut levels = Vec::new();
        for j in factors {
            let mut values = BTreeSet::new();
            for row in &data.features {
                let x = row[j];
                if x.fract() != 0. || x.abs() > 9_007_199_254_740_991. {
                    return Err("SDMFLOW_ENM_FACTOR: 分类变量需要可精确表示的整数编码".into());
                }
                values.insert(x as i64);
                if values.len() > 256 {
                    return Err("SDMFLOW_ENM_FACTOR: 每列最多 256 个分类水平".into());
                }
            }
            levels.push((j, values.into_iter().map(|x| x as f64).collect()));
        }
        Ok(Self { limits, levels })
    }

    pub fn java_value(&self, j: usize, x: f64) -> Result<f64> {
        if let Some((_, levels)) = self.levels.iter().find(|(k, _)| *k == j) {
            return Ok((code(levels, x)? + 1) as f64);
        }
        Ok(x)
    }
}

fn code(levels: &[f64], x: f64) -> Result<usize> {
    let i = levels.partition_point(|&v| v < x);
    if levels.get(i) != Some(&x) {
        return Err(format!(
            "SDMFLOW_ENM_UNKNOWN_LEVEL: 未在训练中见到的类别 {x}"
        ));
    }
    Ok(i)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Scale {
    pub alpha: f64,
    pub entropy: f64,
    pub levels: Levels,
}
impl Scale {
    pub fn check(&self, row: &[f64], width: usize) -> Result<()> {
        if row.len() != width || row.iter().any(|v| !v.is_finite()) {
            return Err("SDMFLOW_ENM_ROW: 预测行维度或数值无效".into());
        }
        for (j, levels) in &self.levels {
            code(levels, *row.get(*j).ok_or("SDMFLOW_ENM_LAYOUT")?)?;
        }
        Ok(())
    }

    pub fn response(&self, linear: f64, output: &str, cap_raw: bool) -> Result<f64> {
        let link = linear + self.alpha;
        if !link.is_finite() || !self.entropy.is_finite() {
            return Err("SDMFLOW_ENM_NONFINITE: 模型预测超出有效数值范围".into());
        }
        // density.Project truncates raw density at one. R maxnet does not.
        let link = if cap_raw { link.min(0.) } else { link };
        let eta = link + self.entropy;
        let v = match output {
            "link" => link,
            "raw" | "exponential" => link.exp(),
            "cloglog" => -(-eta.exp()).exp_m1(),
            "logistic" => 1. / (1. + (-eta).exp()),
            _ => return Err("SDMFLOW_ENM_OUTPUT: 未知预测尺度".into()),
        };
        if !v.is_finite() {
            return Err("SDMFLOW_ENM_NONFINITE: 原始输出溢出".into());
        }
        Ok(v)
    }
}
