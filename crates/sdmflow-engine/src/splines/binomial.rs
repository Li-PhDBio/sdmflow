//! A weakly stabilized binomial refit for the pruned hinge design.
//! Complete separation can send coefficients to infinity while the training
//! probabilities barely move. Keep the stopping rule with the saved model.
use super::{logistic, solve, Result};
use nalgebra::{DMatrix, DVector};
use serde::{Deserialize, Serialize};

const LIMIT: usize = 120;
const TOLERANCE: f64 = 1e-8;
const LOGIT_LIMIT: f64 = 30.;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Diagnostics {
    criterion: String,
    tolerance: f64,
    diagonal: f64,
    iterations: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    converged: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    training_rows: Option<usize>,
    relative_change: f64,
    boundary_rows: usize,
    logit_limit: f64,
}
impl Diagnostics {
    pub(super) fn probability(&self, eta: f64) -> f64 {
        inverse(eta, self.logit_limit)
    }
}

// Keep the solver criterion separate from extrapolation risk. A saturated
// logit is a reason to inspect the fit, not evidence that iteration failed.
pub(super) fn diagnostic(fit: Option<&Diagnostics>) -> serde_json::Value {
    let Some(fit) = fit else {
        return serde_json::json!({
            "solver":"unknown", "status":"legacy_unknown", "converged":null,
            "needs_review":true, "iterations":null, "limit":null, "tolerance":null,
            "criterion":null, "final_change":null, "diagonal":null,
            "boundary_rows":null, "training_rows":null, "logit_limit":null
        });
    };
    // 0.27/0.28 archives already retain the change, tolerance and boundary
    // count but do not contain an explicit flag or the training row count.
    let limit = fit.limit.unwrap_or(LIMIT);
    let met = (1..=limit).contains(&fit.iterations)
        && fit.relative_change.is_finite()
        && fit.relative_change < fit.tolerance;
    let converged = fit.converged.unwrap_or(met) && met;
    let status = if !converged {
        "not_converged"
    } else if fit.boundary_rows > 0 {
        "boundary_fit"
    } else {
        "converged"
    };
    serde_json::json!({
        "solver":"stabilized_irls","criterion":fit.criterion,"tolerance":fit.tolerance,
        "iterations":fit.iterations,"limit":limit,"final_change":fit.relative_change,
        "diagonal":fit.diagonal,"converged":converged,"status":status,
        "training_rows":fit.training_rows,"boundary_rows":fit.boundary_rows,
        "logit_limit":fit.logit_limit,"needs_review":!converged || fit.boundary_rows>0
    })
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
    for iterations in 1..=LIMIT {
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
                    limit: Some(LIMIT),
                    converged: Some(true),
                    training_rows: Some(y.len()),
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
