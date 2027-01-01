//! Continuous environmental diagnostics and common-domain raster overlap.
use super::Result;
use serde::{Deserialize, Serialize};

/// Clamp the raw predictor only. A model may independently clamp derived
/// features; this function cannot override such internal limits.
pub fn clamp(value: f64, lower: Option<f64>, upper: Option<f64>) -> Result<f64> {
    if !value.is_finite()
        || lower.is_some_and(|x| !x.is_finite())
        || upper.is_some_and(|x| !x.is_finite())
        || matches!((lower,upper),(Some(a),Some(b)) if a>b)
    {
        return Err("SDMFLOW_ENM_CLAMP: 待裁剪值和边界须有限，下界不能大于上界".into());
    }
    Ok(value
        .max(lower.unwrap_or(f64::NEG_INFINITY))
        .min(upper.unwrap_or(f64::INFINITY)))
}
pub fn clamp_row(row: &[f64], bounds: &[(Option<f64>, Option<f64>)]) -> Result<Vec<f64>> {
    if row.is_empty() || bounds.len() != row.len() {
        return Err("SDMFLOW_ENM_CLAMP_SHAPE: 变量与边界数量不一致".into());
    }
    row.iter()
        .zip(bounds)
        .map(|(&v, &(lo, hi))| clamp(v, lo, hi))
        .collect()
}

/// predicts::mess uses the right-continuous empirical distribution.
/// The fitted reference is argument v and the scored row corresponds to x.
#[derive(Debug, Clone)]
pub struct Mess {
    columns: Vec<Vec<f64>>,
}
impl Mess {
    pub fn new(reference: &[Vec<f64>]) -> Result<Self> {
        let width = reference.first().map_or(0, Vec::len);
        if width == 0
            || reference.len() < 2
            || reference
                .iter()
                .any(|r| r.len() != width || r.iter().any(|x| !x.is_finite()))
        {
            return Err("SDMFLOW_ENM_MESS_REFERENCE: 至少需要两条等长的完整连续参考记录".into());
        }
        let mut columns = Vec::with_capacity(width);
        for j in 0..width {
            let mut values = reference.iter().map(|r| r[j]).collect::<Vec<_>>();
            values.sort_unstable_by(f64::total_cmp);
            let range = values[values.len() - 1] - values[0];
            if !range.is_finite() || range == 0. {
                return Err(format!(
                    "SDMFLOW_ENM_MESS_CONSTANT: 第 {} 个参考变量无有效跨度",
                    j + 1
                ));
            }
            columns.push(values);
        }
        Ok(Self { columns })
    }

    fn similarities<'a>(
        &'a self,
        row: &'a [f64],
    ) -> Result<impl Iterator<Item = Result<f64>> + 'a> {
        if row.len() != self.columns.len() || row.iter().any(|v| !v.is_finite()) {
            return Err("SDMFLOW_ENM_MESS_ROW: 预测行维度不符或含有非有限值".into());
        }
        Ok(self.columns.iter().zip(row).map(|(v, &x)| {
            let (lo, hi) = (v[0], v[v.len() - 1]);
            let score = if x < lo {
                (x - lo) / (hi - lo) * 100.
            } else if x >= hi {
                (hi - x) / (hi - lo) * 100.
            } else {
                let f = 100. * v.partition_point(|&r| r <= x) as f64 / v.len() as f64;
                2. * f.min(100. - f)
            };
            if !score.is_finite() {
                return Err("SDMFLOW_ENM_MESS_RANGE: 环境相似性超出数值范围".into());
            }
            Ok(score)
        }))
    }
    pub fn details(&self, row: &[f64]) -> Result<Vec<f64>> {
        self.similarities(row)?.collect()
    }
    pub fn score(&self, row: &[f64]) -> Result<f64> {
        self.similarities(row)?
            .try_fold(f64::INFINITY, |min, x| Ok(min.min(x?)))
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Overlap {
    pub d: f64,
    pub i: f64,
    pub n: usize,
}

/// Common-mask Schoener D and Hellinger I. NaN indicates NoData. Both
/// normalizations exclude that cell, even if the other map has a value there.
pub fn overlap(x: &[f64], y: &[f64]) -> Result<Overlap> {
    if x.is_empty() || x.len() != y.len() {
        return Err("SDMFLOW_ENM_OVERLAP_SHAPE: 需要等长且已对齐的两组预测".into());
    }
    let paired = x
        .iter()
        .copied()
        .zip(y.iter().copied())
        .filter(|(a, b)| !a.is_nan() && !b.is_nan());
    let (mut n, mut max_x, mut max_y) = (0, 0_f64, 0_f64);
    for (a, b) in paired.clone() {
        if !a.is_finite() || !b.is_finite() || a < 0. || b < 0. {
            return Err("SDMFLOW_ENM_OVERLAP_VALUES: 共同有效域的适生度必须非负且有限".into());
        }
        n += 1;
        max_x = max_x.max(a);
        max_y = max_y.max(b);
    }
    if n == 0 {
        return Err("SDMFLOW_ENM_OVERLAP_EMPTY: 无共同有效像元".into());
    }
    if max_x == 0. || max_y == 0. {
        return Err("SDMFLOW_ENM_OVERLAP_ZERO: 共同有效域中至少一组预测总量为零".into());
    }
    let scaled = paired.map(|(a, b)| (a / max_x, b / max_y));
    let (sx, sy) = scaled
        .clone()
        .fold((0., 0.), |(x, y), (a, b)| (x + a, y + b));
    let (mut l1, mut h2) = (0., 0.);
    for (a, b) in scaled {
        let (p, q) = (a / sx, b / sy);
        l1 += (p - q).abs();
        h2 += (p.sqrt() - q.sqrt()).powi(2);
    }
    Ok(Overlap {
        d: (1. - 0.5 * l1).clamp(0., 1.),
        i: (1. - 0.5 * h2).clamp(0., 1.),
        n,
    })
}
