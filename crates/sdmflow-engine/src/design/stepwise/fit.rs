//! Unpenalized GLMs for comparing nested terms on a fixed training subset.
use super::{matrix::Scope, Result};
use crate::model_trait::TrainingData;
use nalgebra::{DMatrix, DVector};
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Family {
    Binomial,
    Poisson,
    Gaussian,
}

impl Family {
    pub fn mean(self, eta: f64) -> f64 {
        match self {
            Self::Binomial => (1. / (1. + (-eta).exp())).clamp(f64::EPSILON, 1. - f64::EPSILON),
            Self::Poisson => eta.exp().max(f64::EPSILON),
            Self::Gaussian => eta,
        }
    }
    fn variance(self, mu: f64) -> f64 {
        match self {
            Self::Binomial => mu * (1. - mu),
            Self::Poisson => mu,
            Self::Gaussian => 1.,
        }
    }
    fn initial(self, y: f64, w: f64, half: bool) -> f64 {
        match self {
            Self::Binomial if half => 0.,
            Self::Binomial => ((w * y + 0.5) / (w * (1. - y) + 0.5)).ln(),
            Self::Poisson if half => 0.5_f64.ln(),
            Self::Poisson => (y + 0.1).ln(),
            Self::Gaussian => y,
        }
    }
    fn deviance(self, y: f64, mu: f64) -> f64 {
        match self {
            Self::Binomial if y == 1. => -2. * mu.ln(),
            Self::Binomial => -2. * (-mu).ln_1p(),
            Self::Poisson if y > 0. => 2. * (y * (y / mu).ln() - y + mu),
            Self::Poisson => 2. * mu,
            Self::Gaussian => (y - mu).powi(2),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Formula,
    Step,
    Fit,
}

pub(super) struct Estimate {
    pub beta: Vec<f64>,
    pub eta: Vec<f64>,
    pub deviance: f64,
}

pub(super) struct Fitter<'a> {
    data: &'a TrainingData,
    weights: Vec<f64>,
    unit: Vec<f64>,
    pub family: Family,
    pub fits: usize,
    work: usize,
}

impl<'a> Fitter<'a> {
    pub fn new(d: &'a TrainingData, response: &str) -> Result<Self> {
        let family = match response {
            "binary" | "presence" => Family::Binomial,
            "abundance" => Family::Gaussian,
            "count" => Family::Poisson,
            _ => return Err("SDMFLOW_GLM_FAMILY".into()),
        };
        let n = d.n_samples();
        if n < 2 || n != d.features.len() || d.labels.iter().any(|v| !v.is_finite()) {
            return Err("SDMFLOW_GLM_ROWS: 需要行数一致、数值有限的训练数据".into());
        }
        if family == Family::Binomial
            && (d.labels.iter().any(|&v| v != 0. && v != 1.)
                || !d.labels.contains(&1.)
                || !d.labels.contains(&0.))
        {
            return Err("SDMFLOW_GLM_CLASSES: 训练折需要两类二元记录".into());
        }
        if family == Family::Poisson
            && (d.labels.iter().any(|&v| v < 0. || v.fract() != 0.)
                || d.labels.iter().all(|&v| v == 0.))
        {
            return Err("SDMFLOW_GLM_COUNTS: 计数响应须为非负整数并至少有一个正数".into());
        }
        let unit = vec![1.; n];
        let weights = d.weights.clone().unwrap_or_else(|| unit.clone());
        if weights.len() != n || weights.iter().any(|&v| v <= 0. || !v.is_finite()) {
            return Err("SDMFLOW_GLM_WEIGHTS: 权重须逐行对应，且为有限正数".into());
        }
        Ok(Self {
            data: d,
            weights,
            unit,
            family,
            fits: 0,
            work: 0,
        })
    }

    pub fn fit(&mut self, scope: &Scope, groups: &[usize], mode: Mode) -> Result<Estimate> {
        let ids = scope.ids(groups);
        let y = &self.data.labels;
        let (n, p) = (y.len(), ids.len() + 1);
        if n <= p {
            return Err("SDMFLOW_GLM_NO_DF: 模型没有剩余自由度".into());
        }
        let w = if mode == Mode::Formula {
            &self.unit
        } else {
            &self.weights
        };
        let family = self.family;
        let mut eta: Vec<_> = y
            .iter()
            .zip(w)
            .map(|(&label, &mass)| family.initial(label, mass, mode == Mode::Step))
            .collect();
        let dev = |eta: &[f64]| {
            eta.iter()
                .enumerate()
                .map(|(i, &v)| w[i] * family.deviance(y[i], family.mean(v)))
                .sum::<f64>()
        };
        let mut last = dev(&eta);
        self.fits += 1;
        for _ in 0..25 {
            self.work = self.work.saturating_add(n * p * p);
            if self.fits > 4096 || self.work > 600_000_000 {
                return Err("SDMFLOW_GLM_WORK_LIMIT: 折内 GLM 选择超过 4096 次拟合或计算预算，请减少变量或交互".into());
            }
            let mut z = DVector::zeros(n);
            let mut root = vec![0.; n];
            for i in 0..n {
                let mu = family.mean(eta[i]);
                let variance = family.variance(mu);
                root[i] = (w[i] * variance).sqrt();
                z[i] = root[i] * (eta[i] + (y[i] - mu) / variance);
            }
            let beta = weighted_qr(scope, &ids, &root, z)?;
            for (i, v) in eta.iter_mut().enumerate() {
                *v = beta[0]
                    + ids
                        .iter()
                        .enumerate()
                        .map(|(j, &col)| beta[j + 1] * scope.columns[col][i])
                        .sum::<f64>();
            }
            let deviance = dev(&eta);
            if !deviance.is_finite() {
                return Err("SDMFLOW_GLM_NONFINITE: 拟合离差非有限".into());
            }
            if family == Family::Gaussian || (deviance - last).abs() / (0.1 + deviance.abs()) < 1e-8
            {
                return Ok(Estimate {
                    beta,
                    eta,
                    deviance,
                });
            }
            last = deviance;
        }
        Err("SDMFLOW_GLM_NOT_CONVERGED: 25 次迭代后未收敛".into())
    }

    /// MASS compares changes in deviance within a step. Its printed values
    /// use extractAIC.glm, including rounded binomial trial counts.
    pub fn objective(&self, fit: &Estimate, k: f64) -> f64 {
        let n = fit.eta.len() as f64;
        let dev = if self.family == Family::Gaussian {
            n * (fit.deviance / n).ln()
        } else {
            fit.deviance
        };
        dev + k * fit.beta.len() as f64
    }

    pub fn criterion(&self, fit: &Estimate, k: f64) -> Result<f64> {
        let y = &self.data.labels;
        let n = y.len() as f64;
        let ll = match self.family {
            Family::Gaussian => {
                n * ((fit.deviance / n * std::f64::consts::TAU).ln() + 1.) + 2.
                    - self.weights.iter().map(|v| v.ln()).sum::<f64>()
            }
            Family::Binomial => fit
                .eta
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    self.weights[i].round_ties_even()
                        * self.family.deviance(y[i], self.family.mean(v))
                })
                .sum(),
            Family::Poisson => fit
                .eta
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    2. * self.weights[i]
                        * (self.family.mean(v) - y[i] * v
                            + statrs::function::gamma::ln_gamma(y[i] + 1.))
                })
                .sum(),
        };
        let score = ll + k * fit.beta.len() as f64;
        if !score.is_finite() {
            return Err("SDMFLOW_GLM_CRITERION_UNDEFINED: 信息准则非有限".into());
        }
        Ok(score)
    }
}

fn weighted_qr(
    scope: &Scope,
    ids: &[usize],
    root: &[f64],
    mut z: DVector<f64>,
) -> Result<Vec<f64>> {
    let p = ids.len() + 1;
    let a = DMatrix::from_fn(root.len(), p, |i, j| {
        if j == 0 {
            root[i]
        } else {
            scope.columns[ids[j - 1]][i] * root[i]
        }
    });
    if a.iter().chain(z.iter()).any(|v| !v.is_finite()) {
        return Err("SDMFLOW_GLM_NONFINITE".into());
    }
    let qr = a.qr();
    qr.q_tr_mul(&mut z);
    let r = qr.r();
    let tol = 1e-11 * r[(0, 0)].abs();
    if (0..p).any(|j| r[(j, j)].abs() <= tol) {
        return Err("SDMFLOW_GLM_ALIASED: 训练设计矩阵中存在冗余列".into());
    }
    let b = r
        .solve_upper_triangular(&z.rows(0, p).into_owned())
        .ok_or("SDMFLOW_GLM_SINGULAR")?;
    Ok(b.as_slice().to_vec())
}
