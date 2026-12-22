mod categories;
use crate::evaluation::quantile;
use crate::model_trait::TrainingData;
use crate::models::Standard;
use nalgebra::{DMatrix, DVector};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Serialize, Deserialize, Clone)]
enum Term {
    Constant,
    Linear(usize),
    Hinge(usize, f64, f64),
    Cubic(usize, f64, f64),
}
impl Term {
    fn value(&self, x: &[f64]) -> f64 {
        match *self {
            Self::Constant => 1.,
            Self::Linear(j) => x[j],
            Self::Hinge(j, k, s) => ((x[j] - k) * s).max(0.),
            Self::Cubic(j, k, h) => {
                let z = ((x[j] - k) / h).abs();
                if z < 1. {
                    (4. - 6. * z * z + 3. * z * z * z) / 6.
                } else if z < 2. {
                    (2. - z).powi(3) / 6.
                } else {
                    0.
                }
            }
        }
    }
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Spline {
    scale: Standard,
    terms: Vec<Term>,
    coefficients: Vec<f64>,
    bounds: Vec<(f64, f64)>,
    #[serde(rename = "spline_type")]
    kind: String,
    family: String,
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn logistic(v: f64) -> f64 {
    1. / (1. + (-v).exp())
}
fn orthogonal(mut col: Vec<f64>, basis: &[Vec<f64>]) -> Option<Vec<f64>> {
    for q in basis {
        let projection = dot(&col, q);
        for (v, x) in col.iter_mut().zip(q) {
            *v -= x * projection
        }
    }
    let n = dot(&col, &col).sqrt();
    if n < 1e-8 || !n.is_finite() {
        return None;
    }
    for v in &mut col {
        *v /= n;
    }
    Some(col)
}
fn design(x: &[Vec<f64>], basis: &[Term]) -> DMatrix<f64> {
    DMatrix::from_fn(x.len(), basis.len(), |r, j| basis[j].value(&x[r]))
}
fn solve(
    x: &DMatrix<f64>,
    y: &[f64],
    weight: &[f64],
    penalty: &DMatrix<f64>,
) -> Result<DVector<f64>> {
    let mut a = x.clone();
    for i in 0..a.ncols() {
        let col = a.column_mut(i);
        for (s, w) in col.into_iter().zip(weight) {
            *s *= w;
        }
    }
    let v = a.tr_mul(&DVector::from_column_slice(y));
    let cov = a.tr_mul(x) + penalty;
    let f = cov.cholesky().ok_or("SDMFLOW_SINGULAR_FIT")?;
    let b = f.solve(&v);
    if b.iter().any(|v| !v.is_finite()) {
        return Err("SDMFLOW_NONFINITE_FIT".into());
    }
    Ok(b)
}

fn mars(
    x: &[Vec<f64>],
    y: &[f64],
    weight: &[f64],
    discriminant: bool,
    penalty: f64,
) -> Result<Vec<Term>> {
    let n = x.len();
    let p = x[0].len();
    let mut candidates = Vec::new();
    for j in 0..p {
        let mut v = x.iter().map(|r| r[j]).collect::<Vec<_>>();
        v.sort_by(f64::total_cmp);
        candidates.push(Term::Linear(j));
        for q in 1..20 {
            let k = quantile(&v, q as f64 / 20.);
            if k <= v[0] || k >= v[n - 1] {
                continue;
            }
            candidates.push(Term::Hinge(j, k, 1.));
        }
    }
    let mut chosen = vec![Term::Constant];
    let mut ortho = vec![];
    let roots: Vec<_> = weight.iter().map(|w| w.sqrt()).collect();
    let target = y.iter().zip(&roots).map(|(v, w)| v * w).collect::<Vec<_>>();
    ortho.push(orthogonal(roots.clone(), &[]).ok_or("SDMFLOW_NO_WEIGHT")?);
    let avg = dot(&target, &ortho[0]);
    let start = dot(&target, &target) - avg * avg;
    let mut error = start;
    let cap = if discriminant {
        (p * 2 + 1).clamp(4, 21)
    } else {
        (p * 3 + 5).clamp(8, 32)
    };
    while chosen.len() < cap.min(n.saturating_sub(1)) {
        let mut best = None;
        let mut gain = 0.;
        for (idx, t) in candidates.iter().enumerate() {
            let col = x
                .iter()
                .zip(&roots)
                .map(|(row, w)| t.value(row) * w)
                .collect();
            let Some(q) = orthogonal(col, &ortho) else {
                continue;
            };
            let amount = dot(&q, &target).powi(2);
            if amount > gain {
                gain = amount;
                best = Some((idx, q));
            }
        }
        let Some((i, q)) = best else { break };
        if gain < start * 1e-4 {
            break;
        }
        chosen.push(candidates.swap_remove(i));
        ortho.push(q);
        error -= gain;
        if error <= 1e-8 {
            break;
        }
    }
    let mut best = chosen.clone();
    let mut lowest = f64::INFINITY;
    loop {
        let a = design(x, &chosen);
        let k = chosen.len();
        let mut weighted = a.clone();
        for i in 0..k {
            for (j, w) in weight.iter().enumerate() {
                weighted[(j, i)] *= w;
            }
        }
        let gram = weighted.tr_mul(&a) + DMatrix::<f64>::identity(k, k) * 1e-10;
        let inv = gram.try_inverse().ok_or("SDMFLOW_MARS_SINGULAR")?;
        let beta = &inv * weighted.tr_mul(&DVector::from_column_slice(y));
        let fitted = &a * &beta;
        let rss = y
            .iter()
            .zip(fitted.iter())
            .zip(weight)
            .map(|((v, f), w)| (v - f).powi(2) * w)
            .sum::<f64>();
        let cost = (k as f64 + penalty * (k - 1) as f64) / n as f64;
        if cost < 1. {
            let gcv = rss / (n as f64 * (1. - cost).powi(2));
            if gcv < lowest {
                best = chosen.clone();
                lowest = gcv
            }
        }
        if k <= 1 {
            break;
        }
        let remove = (1..k)
            .min_by(|&a, &b| {
                (beta[a].powi(2) / inv[(a, a)]).total_cmp(&(beta[b].powi(2) / inv[(b, b)]))
            })
            .unwrap();
        chosen.remove(remove);
    }
    Ok(best)
}

impl Spline {
    pub fn fit(data: &TrainingData, kind: &str, smooth: f64) -> Result<Self> {
        Self::family(data, kind, smooth, "binary")
    }
    pub fn family(data: &TrainingData, kind: &str, smooth: f64, family: &str) -> Result<Self> {
        Self::with_basis(data, kind, smooth, family, None)
    }
    pub(crate) fn categorical(
        data: &TrainingData,
        classes: usize,
        penalty: f64,
    ) -> Result<Vec<Self>> {
        let basis = categories::basis(data, classes, penalty)?;
        let mut work = data.clone();
        (0..classes)
            .map(|k| {
                for (v, &label) in work.labels.iter_mut().zip(&data.labels) {
                    *v = f64::from(label == k as f64);
                }
                Self::with_basis(&work, "MARS", penalty, "binary", Some(&basis))
            })
            .collect()
    }
    fn with_basis(
        data: &TrainingData,
        kind: &str,
        smooth: f64,
        family: &str,
        shared: Option<&[Term]>,
    ) -> Result<Self> {
        let scale = Standard::learn(&data.features)?;
        let n = data.n_samples();
        let p = data.n_features();
        if n.saturating_mul(p) > 2_000_000 {
            return Err("SDMFLOW_SPLINE_LIMIT".into());
        }
        let weights = data.weights.clone().unwrap_or_else(|| vec![1.; n]);
        let x: Vec<_> = data.features.iter().map(|r| scale.transform(r)).collect();
        let bounds = (0..p)
            .map(|j| {
                x.iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), row| {
                        (a.min(row[j]), b.max(row[j]))
                    })
            })
            .collect::<Vec<_>>();
        let y = &data.labels;
        let mut basis = vec![Term::Constant];
        let gam = kind == "GAM";
        let mut blocks = vec![];
        if let Some(shared) = shared {
            basis = shared.to_vec();
        } else if gam {
            for (j, &(lo, hi)) in bounds.iter().enumerate() {
                let h = (hi - lo) / 7.;
                let offset = basis.len();
                for index in -1..=8 {
                    basis.push(Term::Cubic(j, lo + h * index as f64, h))
                }
                blocks.push(offset);
            }
        } else if kind == "GLM" {
            basis.extend((0..p).map(Term::Linear));
        } else {
            basis = mars(&x, y, &weights, kind == "FDA", smooth)?;
        }
        let m = basis.len();
        if m * n > 12_000_000 {
            return Err("SDMFLOW_SPLINE_MEMORY".into());
        }
        let a = design(&x, &basis);
        let mut penalty =
            DMatrix::<f64>::identity(m, m) * if kind == "GLM" { smooth } else { 1e-6 };
        if kind == "GLM" {
            penalty[(0, 0)] = 0.;
        }
        if gam {
            for index in blocks {
                for k in index..index + 8 {
                    for (i, di) in [1., -2., 1.].iter().enumerate() {
                        for (j, dj) in [1., -2., 1.].iter().enumerate() {
                            penalty[(k + i, k + j)] += di * dj * smooth.max(0.01);
                        }
                    }
                }
            }
        }
        let coef = if family == "abundance" {
            solve(&a, y, &weights, &penalty)?
        } else if kind == "FDA" {
            let b = solve(&a, y, &weights, &penalty)?;
            let scores = &a * &b;
            let mut size = [0.; 2];
            let mut mean = [0.; 2];
            for i in 0..n {
                let c = y[i] as usize;
                size[c] += weights[i];
                mean[c] += weights[i] * scores[i];
            }
            for j in 0..2 {
                mean[j] /= size[j];
            }
            let variance = (0..n)
                .map(|i| weights[i] * (scores[i] - mean[y[i] as usize]).powi(2))
                .sum::<f64>()
                / (size[0] + size[1]);
            let factor = (mean[1] - mean[0]) / variance.max(1e-7);
            let mut b = b * factor;
            b[0] += (size[1] / size[0]).ln() - factor * (mean[0] + mean[1]) / 2.;
            b
        } else {
            let mut b = DVector::<f64>::zeros(m);
            if family == "count" {
                b[0] = (y.iter().sum::<f64>() / n as f64).max(1e-8).ln()
            }
            let mut converged = false;
            for _ in 0..120 {
                let eta = &a * &b;
                let mut z = vec![0.; n];
                let mut w = vec![0.; n];
                for i in 0..n {
                    let mu = if family == "count" {
                        eta[i].clamp(-30., 30.).exp()
                    } else {
                        logistic(eta[i]).clamp(1e-10, 1. - 1e-10)
                    };
                    let var = if family == "count" {
                        mu
                    } else {
                        mu * (1. - mu)
                    };
                    z[i] = eta[i] + (y[i] - mu) / var;
                    w[i] = var * weights[i];
                }
                let next = solve(&a, &z, &w, &penalty)?;
                let delta = (&next - &b).norm();
                b = next;
                if delta < 1e-6 * (1. + b.norm()) {
                    converged = true;
                    break;
                }
            }
            if !converged {
                return Err("SDMFLOW_SPLINE_NOT_CONVERGED".into());
            }
            b
        };
        Ok(Self {
            scale,
            terms: basis,
            coefficients: coef.as_slice().to_vec(),
            bounds,
            kind: kind.into(),
            family: family.into(),
        })
    }
    pub fn predict(&self, values: &[f64]) -> f64 {
        if values.len() != self.bounds.len() {
            return f64::NAN;
        }
        let mut row = self.scale.transform(values);
        if self.kind == "GAM" {
            for (x, &(a, b)) in row.iter_mut().zip(&self.bounds) {
                *x = x.clamp(a, b)
            }
        }
        let eta = self
            .terms
            .iter()
            .zip(&self.coefficients)
            .map(|(t, b)| t.value(&row) * b)
            .sum::<f64>();
        match self.family.as_str() {
            "count" => eta.exp(),
            "abundance" | "ordinal_link" => eta,
            _ => logistic(eta),
        }
    }
}
