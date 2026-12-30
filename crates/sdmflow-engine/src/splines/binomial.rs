//! A weakly stabilized binomial refit for the pruned hinge design.
//! Complete separation can send coefficients to infinity while the training
//! probabilities barely move. Keep the stopping rule with the saved model.
use super::{logistic, solve, Result};
use nalgebra::{DMatrix, DVector};
use serde::{Deserialize, Serialize};

const TOLERANCE: f64 = 1e-8;
const LOGIT_LIMIT: f64 = 30.;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Diagnostics {
    criterion: String,
    tolerance: f64,
    diagonal: f64,
    iterations: usize,
    relative_change: f64,
    boundary_rows: usize,
    logit_limit: f64,
}
impl Diagnostics {
    pub(super) fn probability(&self, eta: f64) -> f64 {
        inverse(eta, self.logit_limit)
    }
}

// Match the saturation convention of the binomial logit in R, including ties.
fn inverse(eta: f64, limit: f64) -> f64 {
    if eta < -limit {
        f64::EPSILON
    } else if eta > limit {
        1. - f64::EPSILON
    } else {
        logistic(eta)
    }
}

fn criterion(eta: &DVector<f64>, y: &[f64], w: &[f64], diagonal: f64, b: &DVector<f64>) -> f64 {
    let nll = eta
        .iter()
        .zip(y)
        .zip(w)
        .map(|((&v, &response), &weight)| {
            let z = if response == 1. { -v } else { v };
            weight * (z.max(0.) + (-z.abs()).exp().ln_1p())
        })
        .sum::<f64>();
    2. * nll + diagonal * b.norm_squared()
}

pub(super) fn fit(
    a: &DMatrix<f64>,
    y: &[f64],
    weights: &[f64],
    penalty: &DMatrix<f64>,
) -> Result<(DVector<f64>, Diagnostics)> {
    let mut eta = DVector::from_iterator(
        y.len(),
        y.iter()
            .zip(weights)
            .map(|(&v, &w)| ((w * v + 0.5) / (w * (1. - v) + 0.5)).ln()),
    );
    let mut z = vec![0.; y.len()];
    let mut w = z.clone();
    let mut beta = DVector::zeros(a.ncols());
    let mut previous = f64::INFINITY;
    let diagonal = penalty[(0, 0)];
    for iterations in 1..=120 {
        for i in 0..y.len() {
            let mu = inverse(eta[i], LOGIT_LIMIT);
            let v = mu * (1. - mu);
            z[i] = eta[i] + (y[i] - mu) / v;
            w[i] = v * weights[i];
        }
        let mut next = solve(a, &z, &w, penalty)?;
        eta = a * &next;
        let mut dev = criterion(&eta, y, weights, diagonal, &next);
        // Guard against overshooting when almost all observations are of one class.
        for _ in 0..32 {
            if dev <= previous {
                break;
            }
            next = (&next + &beta) * 0.5;
            eta = a * &next;
            dev = criterion(&eta, y, weights, diagonal, &next);
        }
        let relative_change = (dev - previous).abs() / (0.1 + dev);
        if !dev.is_finite() || dev > previous + TOLERANCE * (0.1 + dev) {
            return Err("SDMFLOW_SPLINE_NOT_CONVERGED".into());
        }
        if relative_change < TOLERANCE {
            return Ok((
                next,
                Diagnostics {
                    criterion: "relative_penalized_deviance".into(),
                    tolerance: TOLERANCE,
                    diagonal,
                    iterations,
                    relative_change,
                    boundary_rows: eta.iter().filter(|v| v.abs() > LOGIT_LIMIT).count(),
                    logit_limit: LOGIT_LIMIT,
                },
            ));
        }
        previous = dev;
        beta = next;
    }
    Err("SDMFLOW_SPLINE_NOT_CONVERGED".into())
}
