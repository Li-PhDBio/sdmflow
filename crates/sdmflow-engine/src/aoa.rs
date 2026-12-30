//! Numeric L2 area of applicability, following Meyer & Pebesma (2021),
//! doi:10.1111/2041-210X.13650. Only the pairwise normalizer may be sampled.
//! Both leave-group-out and prediction neighbors are always exact.

use serde::Serialize;
mod encoding;
mod index;
pub use encoding::Encoding;
mod normalizer;
pub use normalizer::{Normalization, MAX_PAIR_SAMPLE, MIN_PAIR_SAMPLE};

pub const MAX_ROWS: usize = 10_000;
pub const LARGE_MAX_ROWS: usize = 200_000;
pub const MAX_COLUMNS: usize = 24;
const CANCELLED: &str = "SDMFLOW_CANCELLED: 已取消模型适用范围计算";

#[derive(Clone, Copy, Default, Debug, serde::Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DensityBoundary {
    #[default]
    Inclusive,
    Strict,
}

#[derive(Clone, Copy)]
enum Neighborhood {
    Closed(f64),
    StrictDi { mean: f64, threshold: f64 },
}
impl Neighborhood {
    // Use the same comparison for visiting points and pruning the opposite branch.
    fn includes(self, distance: f64) -> bool {
        match self {
            Self::Closed(r) => distance <= r,
            Self::StrictDi { mean, threshold } => distance / mean < threshold,
        }
    }
}

#[derive(Debug)]
struct Point {
    x: Box<[f64]>,
    row: usize,
    fold: usize,
    uniform: bool,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Prediction {
    pub di: f64,
    pub inside: bool,
}

#[derive(Debug)]
pub struct Aoa {
    scaling: Scaling,
    points: Vec<Point>,
    mean_distance: f64,
    normalization: Normalization,
    training_di: Vec<Option<f64>>,
    threshold: f64,
}

impl Aoa {
    /// Omit folds for leave-one-out. Zero marks a training-only row.
    pub fn fit(
        rows: &[Vec<f64>],
        folds: Option<&[usize]>,
        weights: Option<&[f64]>,
    ) -> Result<Self, String> {
        Self::fit_with_cancel(rows, folds, weights, || false)
    }

    pub fn fit_with_cancel(
        rows: &[Vec<f64>],
        folds: Option<&[usize]>,
        weights: Option<&[f64]>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, String> {
        Self::fit_mode(rows, folds, weights, 0, 0, cancelled)
    }

    /// Sample only the mean distance. Use zero for the standard all-pairs computation.
    pub fn fit_large(
        rows: &[Vec<f64>],
        folds: &[usize],
        weights: Option<&[f64]>,
        pair_sample: usize,
        seed: u64,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, String> {
        Self::fit_mode(rows, Some(folds), weights, pair_sample, seed, cancelled)
    }

    fn fit_mode(
        rows: &[Vec<f64>],
        folds: Option<&[usize]>,
        weights: Option<&[f64]>,
        pair_sample: usize,
        seed: u64,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, String> {
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let n = rows.len();
        let width = rows.first().map_or(0, Vec::len);
        let limit = Self::row_limit(pair_sample)?;
        if !(2..=limit).contains(&n) || !(1..=MAX_COLUMNS).contains(&width) {
            return Err(format!(
                "SDMFLOW_AOA_SIZE: 需要 2–{limit} 条记录和 1–{MAX_COLUMNS} 个编码后的数值变量"
            ));
        }
        if folds.is_some_and(|f| f.len() != n || f.iter().filter(|&&v| v != 0).count() < 2) {
            return Err("SDMFLOW_AOA_FOLDS: 每行需对应折号且至少两行可用于验证".into());
        }
        let scaling = Scaling::fit(rows, width, weights)?;
        let mut points = Vec::with_capacity(n);
        for (i, row) in rows.iter().enumerate() {
            if i % 4096 == 0 && cancelled() {
                return Err(CANCELLED.into());
            }
            let mut x = vec![0.; width].into_boxed_slice();
            scaling.transform(row, &mut x)?;
            points.push(Point {
                x,
                row: i,
                fold: folds.map_or(i + 1, |f| f[i]),
                uniform: false,
            });
        }
        let (mean_distance, normalization, training_di) = if pair_sample == 0 {
            let (mean, di) = distances(&points, folds, &cancelled)?;
            index::build(&mut points, 0, width);
            (mean, Normalization::exact(n), di)
        } else {
            let (mean, stats) = normalizer::sample(&points, pair_sample, seed, &cancelled)?;
            index::build(&mut points, 0, width);
            let di = group_nearest(&points, mean, &cancelled)?;
            (mean, stats, di)
        };
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let mut valid: Vec<_> = training_di.iter().flatten().copied().collect();
        valid.sort_unstable_by(f64::total_cmp);
        let q1 = crate::evaluation::quantile(&valid, 0.25);
        let q3 = crate::evaluation::quantile(&valid, 0.75);
        let threshold = (q3 + 1.5 * (q3 - q1)).min(valid[valid.len() - 1]);

        Ok(Self {
            scaling,
            points,
            mean_distance,
            normalization,
            training_di,
            threshold,
        })
    }

    pub fn row_limit(pair_sample: usize) -> Result<usize, String> {
        match pair_sample{
            0=>Ok(MAX_ROWS),
            MIN_PAIR_SAMPLE..=MAX_PAIR_SAMPLE=>Ok(LARGE_MAX_ROWS),
            _=>Err(format!("SDMFLOW_AOA_PAIR_SAMPLE: 点对抽样量须为 0 或 {MIN_PAIR_SAMPLE} 至 {MAX_PAIR_SAMPLE}"))
        }
    }

    pub fn predict(&self, x: &[f64]) -> Result<Prediction, String> {
        self.query(x, None).map(|(prediction, _)| prediction)
    }

    /// Count every training row on or inside the radius. CAST 1.1.2 LPD
    /// excludes ties at the boundary; our closed ball includes exact matches at zero.
    pub fn density(&self, x: &[f64]) -> Result<usize, String> {
        self.predict_with_density(x).map(|(_, count)| count)
    }

    pub fn predict_with_density(&self, x: &[f64]) -> Result<(Prediction, usize), String> {
        self.predict_with_boundary(x, DensityBoundary::Inclusive)
    }

    pub fn predict_with_boundary(
        &self,
        x: &[f64],
        boundary: DensityBoundary,
    ) -> Result<(Prediction, usize), String> {
        let area = match boundary {
            DensityBoundary::Inclusive => Neighborhood::Closed(self.radius()),
            DensityBoundary::Strict => Neighborhood::StrictDi {
                mean: self.mean_distance,
                threshold: self.threshold,
            },
        };
        self.query(x, Some(area))
    }

    fn query(
        &self,
        x: &[f64],
        radius: Option<Neighborhood>,
    ) -> Result<(Prediction, usize), String> {
        let mut buf = [0.; MAX_COLUMNS];
        let point = &mut buf[..self.means().len()];
        self.scaling.transform(x, point)?;
        let (distance, count) = index::query(&self.points, point, None, radius);
        let di = distance / self.mean_distance;
        if !di.is_finite() {
            return Err("SDMFLOW_AOA_DISTANCE: 预测距离超出可表示范围".into());
        }
        Ok((
            Prediction {
                di,
                inside: di <= self.threshold,
            },
            count,
        ))
    }

    /// Radius in the standardized, weighted predictor space, not geographic distance.
    pub fn radius(&self) -> f64 {
        self.threshold * self.mean_distance
    }
    pub fn normalization(&self) -> &Normalization {
        &self.normalization
    }

    pub fn threshold(&self) -> f64 {
        self.threshold
    }
    pub fn mean_distance(&self) -> f64 {
        self.mean_distance
    }
    pub fn means(&self) -> &[f64] {
        &self.scaling.means
    }
    pub fn scales(&self) -> &[f64] {
        &self.scaling.scales
    }
    pub fn weights(&self) -> &[f64] {
        &self.scaling.weights
    }
    pub fn training_di(&self) -> &[Option<f64>] {
        &self.training_di
    }
}

#[derive(Debug)]
struct Scaling {
    means: Vec<f64>,
    scales: Vec<f64>,
    weights: Vec<f64>,
}

impl Scaling {
    fn fit(rows: &[Vec<f64>], width: usize, weights: Option<&[f64]>) -> Result<Self, String> {
        let weights = weights.map_or_else(|| vec![1.; width], <[f64]>::to_vec);
        if weights.len() != width
            || weights.iter().any(|&v| !v.is_finite() || v < 0.)
            || !weights.iter().any(|&v| v > 0.)
        {
            return Err("SDMFLOW_AOA_WEIGHTS: 每列需一个非负有限权重，且至少一项为正".into());
        }
        let mut means = vec![0.; width];
        let mut scales = vec![0.; width];
        for (i, row) in rows.iter().enumerate() {
            if row.len() != width || row.iter().any(|x| !x.is_finite()) {
                return Err(format!(
                    "SDMFLOW_AOA_ROW: 第 {} 行变量数量不符或数值无效",
                    i + 1
                ));
            }
            for j in 0..width {
                let d = row[j] - means[j];
                means[j] += d / (i + 1) as f64;
                scales[j] += d * (row[j] - means[j]);
            }
        }
        for (j, scale) in scales.iter_mut().enumerate() {
            *scale = (*scale / (rows.len() - 1) as f64).sqrt();
            if !scale.is_finite() || (*scale == 0. && weights[j] != 0.) {
                return Err(format!(
                    "SDMFLOW_AOA_SCALE: 第 {} 列标准差无效或为零",
                    j + 1
                ));
            }
        }
        Ok(Self {
            means,
            scales,
            weights,
        })
    }

    fn transform(&self, x: &[f64], point: &mut [f64]) -> Result<(), String> {
        if x.len() != point.len() || x.iter().any(|v| !v.is_finite()) {
            return Err("SDMFLOW_AOA_ROW: 预测变量数量不符或数值无效".into());
        }
        for (j, target) in point.iter_mut().enumerate() {
            *target = if self.weights[j] == 0. {
                0.
            } else {
                (x[j] - self.means[j]) / self.scales[j] * self.weights[j]
            };
            if !target.is_finite() {
                return Err(format!("SDMFLOW_AOA_SCALE: 第 {} 列变换溢出", j + 1));
            }
        }
        Ok(())
    }
}

fn squared(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

fn distances(
    points: &[Point],
    folds: Option<&[usize]>,
    cancelled: impl Fn() -> bool,
) -> Result<(f64, Vec<Option<f64>>), String> {
    let n = points.len();
    let mut nearest = vec![f64::INFINITY; n];
    let mut sum = 0.;
    for i in 0..n {
        if cancelled() {
            return Err("SDMFLOW_CANCELLED: 已取消模型适用范围计算".into());
        }
        for j in 0..i {
            let d = squared(&points[i].x, &points[j].x).sqrt();
            sum += d;
            if folds.is_some_and(|f| f[i] == f[j]) {
                continue;
            }
            nearest[i] = nearest[i].min(d);
            nearest[j] = nearest[j].min(d);
        }
    }
    let mean = sum / (n * (n - 1) / 2) as f64;
    if !mean.is_finite() || mean <= 0. {
        return Err("SDMFLOW_AOA_DISTANCE: 训练点的平均距离无效或为零".into());
    }
    let mut di = Vec::with_capacity(n);
    for (i, d) in nearest.into_iter().enumerate() {
        if folds.is_some_and(|f| f[i] == 0) {
            di.push(None);
        } else if d.is_finite() {
            di.push(Some(d / mean));
        } else {
            return Err("SDMFLOW_AOA_FOLDS: 没有可用的折外训练邻点".into());
        }
    }
    Ok((mean, di))
}

fn group_nearest(
    points: &[Point],
    mean: f64,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<Option<f64>>, String> {
    let mut di = vec![None; points.len()];
    for (i, p) in points.iter().enumerate() {
        if i % 128 == 0 && cancelled() {
            return Err(CANCELLED.into());
        }
        if p.fold == 0 {
            continue;
        }
        let (distance, _) = index::query(points, &p.x, Some(p.fold), None);
        let value = distance / mean;
        if !value.is_finite() {
            return Err("SDMFLOW_AOA_FOLDS: 没有可用的折外训练邻点".into());
        }
        di[p.row] = Some(value);
    }
    Ok(di)
}
