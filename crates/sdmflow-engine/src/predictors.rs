//! Per-fold predictor diagnostics. Holdouts are never subtracted from a pooled statistic.
use nalgebra::{linalg::SymmetricEigen, DMatrix};
use serde::Serialize;

const MAX_COLS: usize = 24;
const MAX_FOLDS: usize = 30;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Categorical,
    Constant,
    InsufficientRows,
    Collinear,
    NumericalIssue,
}

#[derive(Debug)]
pub struct Variable {
    pub mean: Option<f64>,
    pub sd: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub vif: Option<f64>,
    pub status: Status,
}

#[derive(Debug)]
pub struct Pair {
    pub x: usize,
    pub y: usize,
    pub pearson: Option<f64>,
    pub status: Status,
}

pub struct Diagnostics {
    pub n_train: usize,
    pub variables: Vec<Variable>,
    pub pairs: Vec<Pair>,
}

/// Coordinates are shifted by the bucket's first observation before Welford updates.
/// Only the upper triangle stores centered sums of products.
#[derive(Clone)]
struct Moments {
    n: usize,
    origin: Vec<f64>,
    mean: Vec<f64>,
    min: Vec<f64>,
    max: Vec<f64>,
    cross: DMatrix<f64>,
}

impl Moments {
    fn empty(p: usize) -> Self {
        Self {
            n: 0,
            origin: vec![0.; p],
            mean: vec![0.; p],
            min: vec![f64::INFINITY; p],
            max: vec![f64::NEG_INFINITY; p],
            cross: DMatrix::zeros(p, p),
        }
    }

    // Parallel Welford update for a single row (other=None) or another bucket.
    fn include(&mut self, base: &[f64], other: Option<&Self>, cols: &[usize]) {
        if self.n == 0 {
            self.origin.copy_from_slice(base);
        }
        let count = other.map_or(1, |m| m.n);
        let ratio = count as f64 / (self.n + count) as f64;
        let scale = self.n as f64 * ratio;
        let mut delta = [0.; MAX_COLS];
        for &i in cols {
            let value = base[i];
            self.min[i] = self.min[i].min(other.map_or(value, |m| m.min[i]));
            self.max[i] = self.max[i].max(other.map_or(value, |m| m.max[i]));
            delta[i] = (value - self.origin[i]) + (other.map_or(0., |m| m.mean[i]) - self.mean[i]);
            self.mean[i] += ratio * delta[i];
        }
        for (k, &i) in cols.iter().enumerate() {
            for &j in &cols[k..] {
                let previous = other.map_or(0., |m| m.cross[(i, j)]);
                self.cross[(i, j)] += previous + scale * delta[i] * delta[j];
            }
        }
        self.n += count;
    }

    fn describe(&self, i: usize, categorical: bool) -> Variable {
        let mut v = Variable {
            mean: None,
            sd: None,
            min: None,
            max: None,
            vif: None,
            status: Status::InsufficientRows,
        };
        if categorical {
            v.status = Status::Categorical;
            return v;
        }
        if self.n == 0 {
            return v;
        }
        v.min = Some(self.min[i]);
        v.max = Some(self.max[i]);
        v.mean = finite(self.origin[i] + self.mean[i]);
        if self.n == 1 {
            return v;
        }
        v.sd = finite((self.cross[(i, i)] / (self.n - 1) as f64).sqrt());
        v.status = if self.min[i] == self.max[i] {
            Status::Constant
        } else if v.mean.is_none() || v.sd.is_none_or(|x| x == 0.) {
            Status::NumericalIssue
        } else if self.n < 3 {
            Status::InsufficientRows
        } else {
            Status::Ok
        };
        v
    }

    fn pair(&self, i: usize, j: usize, vars: &[Variable]) -> Pair {
        let mut pair = Pair {
            x: i,
            y: j,
            pearson: None,
            status: Status::Ok,
        };
        let states = [vars[i].status, vars[j].status];
        for issue in [
            Status::Categorical,
            Status::InsufficientRows,
            Status::Constant,
            Status::NumericalIssue,
        ] {
            if states.contains(&issue) {
                pair.status = issue;
                return pair;
            }
        }
        let r = self.cross[(i, j)] / self.cross[(i, i)].sqrt() / self.cross[(j, j)].sqrt();
        if !r.is_finite() || r.abs() > 1. + 1e-10 {
            pair.status = Status::NumericalIssue;
            return pair;
        }
        pair.pearson = Some(r.clamp(-1., 1.));
        if 1. - r.abs() <= 64. * f64::EPSILON {
            pair.status = Status::Collinear;
        }
        pair
    }
}

fn finite(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

// A zero-eigenvalue direction makes VIF unidentifiable only for columns with
// nonzero loadings in that direction. Unaffected columns retain their own VIF.
pub(crate) fn vifs(corr: DMatrix<f64>) -> Option<Vec<Option<f64>>> {
    let size = corr.ncols();
    if size == 1 {
        return Some(vec![Some(1.)]);
    }
    let eigen = SymmetricEigen::try_new(corr, f64::EPSILON, 4096)?;
    let tol = 64. * f64::EPSILON * size as f64;
    let threshold = tol * eigen.eigenvalues.max().max(1.);
    if eigen
        .eigenvalues
        .iter()
        .any(|&l| !l.is_finite() || l < -threshold)
    {
        return None;
    }
    let mut results = Vec::with_capacity(size);
    for row in 0..size {
        let mut inverse = 0.;
        let mut null_weight = 0.;
        for (col, &lambda) in eigen.eigenvalues.iter().enumerate() {
            let loading = eigen.eigenvectors[(row, col)].powi(2);
            if lambda <= threshold {
                null_weight += loading;
            } else {
                inverse += loading / lambda;
            }
        }
        if !null_weight.is_finite() || !inverse.is_finite() {
            return None;
        }
        results.push((null_weight <= tol).then_some(inverse.max(1.)));
    }
    Some(results)
}

fn set_vifs(n: usize, variables: &mut [Variable], pairs: &[Pair]) {
    let valid: Vec<_> = variables
        .iter()
        .enumerate()
        .filter_map(|(i, v)| (v.status == Status::Ok).then_some(i))
        .collect();
    if valid.is_empty() {
        return;
    }
    let mut matrix = DMatrix::identity(variables.len(), variables.len());
    for pair in pairs {
        if let Some(r) = pair.pearson {
            matrix[(pair.x, pair.y)] = r;
            matrix[(pair.y, pair.x)] = r;
        }
    }
    let numeric = variables.iter().any(|v| v.status == Status::NumericalIssue)
        || pairs.iter().any(|v| v.status == Status::NumericalIssue);
    let values = if !numeric && n > valid.len() {
        vifs(matrix.select_rows(&valid).select_columns(&valid))
    } else {
        None
    };
    for (j, &i) in valid.iter().enumerate() {
        let v = &mut variables[i];
        if let Some(items) = &values {
            v.vif = items[j];
            if v.vif.is_none() {
                v.status = Status::Collinear;
            }
        } else if !numeric && n <= valid.len() {
            v.status = Status::InsufficientRows;
        } else {
            v.status = Status::NumericalIssue;
        }
    }
}

/// Fold zero contains training-only records. No observations are retained.
pub struct FoldPredictors {
    categorical: Vec<bool>,
    continuous: Vec<usize>,
    buckets: Vec<Moments>,
}

impl FoldPredictors {
    pub fn new(categorical: &[bool], folds: usize) -> Result<Self, String> {
        if !(1..=MAX_COLS).contains(&categorical.len()) || !(1..=MAX_FOLDS).contains(&folds) {
            return Err("SDMFLOW_PREDICTOR_QC_SIZE".into());
        }
        Ok(Self {
            categorical: categorical.to_owned(),
            continuous: (0..categorical.len())
                .filter(|&i| !categorical[i])
                .collect(),
            buckets: vec![Moments::empty(categorical.len()); folds + 1],
        })
    }

    pub fn observe(&mut self, fold: usize, row: &[f64]) -> Result<(), String> {
        if row.len() != self.categorical.len() || !row.iter().all(|v| v.is_finite()) {
            return Err("SDMFLOW_PREDICTOR_QC_INPUT".into());
        }
        let bucket = self
            .buckets
            .get_mut(fold)
            .ok_or("SDMFLOW_PREDICTOR_QC_FOLD")?;
        bucket.include(row, None, &self.continuous);
        Ok(())
    }

    pub fn training(&self, held: usize) -> Result<Diagnostics, String> {
        if held == 0 || held >= self.buckets.len() {
            return Err("SDMFLOW_PREDICTOR_QC_FOLD".into());
        }
        let p = self.categorical.len();
        let mut train = Moments::empty(p);
        for (i, part) in self.buckets.iter().enumerate() {
            if i != held && part.n > 0 {
                train.include(&part.origin, Some(part), &self.continuous);
            }
        }
        let mut variables: Vec<_> = (0..p)
            .map(|i| train.describe(i, self.categorical[i]))
            .collect();
        let mut pairs = Vec::with_capacity(p * (p - 1) / 2);
        for i in 0..p {
            for j in i + 1..p {
                pairs.push(train.pair(i, j, &variables));
            }
        }
        set_vifs(train.n, &mut variables, &pairs);
        Ok(Diagnostics {
            n_train: train.n,
            variables,
            pairs,
        })
    }
}
