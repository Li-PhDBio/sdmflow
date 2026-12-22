use crate::{model_trait::TrainingData, models::Fitted};
use serde::{Deserialize, Serialize};
use statrs::distribution::{Continuous, ContinuousCDF, Normal};
type Result<T> = std::result::Result<T, String>;

pub fn prevalence_weights(positive: usize, negative: usize, target: f64) -> Result<(f64, f64)> {
    if positive == 0 || negative == 0 || !(0. < target && target < 1.) {
        return Err("SDMFLOW_PREVALENCE_RANGE".into());
    }
    let weight =
        (10. * negative as f64 / positive as f64 * target / (1. - target)).round_ties_even();
    if !(1. ..=i32::MAX as f64).contains(&weight) {
        return Err("SDMFLOW_PREVALENCE_WEIGHT".into());
    }
    Ok((weight, 10.))
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Probit {
    pub intercept: f64,
    pub slope: f64,
    pub samples: usize,
    pub iterations: usize,
}

impl Probit {
    pub fn fit(obs: &[f64], raw: &[f64], weights: Option<&[f64]>) -> Result<Self> {
        let n = obs.len();
        if n != raw.len()
            || !obs.contains(&0.)
            || !obs.contains(&1.)
            || obs.iter().any(|y| !matches!(*y, 0. | 1.))
            || raw.iter().any(|v| !(0. ..=1.).contains(v))
            || weights.is_some_and(|v| v.len() != n || v.iter().any(|w| !w.is_finite() || *w <= 0.))
        {
            return Err("SDMFLOW_CALIBRATION_INPUT".into());
        }
        let normal = Normal::new(0., 1.).unwrap();
        let x = raw
            .iter()
            .map(|v| (1000. * v).round_ties_even() / 1000.)
            .collect::<Vec<_>>();
        let w = |i: usize| weights.map_or(1., |v| v[i]);
        if x.iter().all(|t| t == &x[0]) {
            let positive = (0..n).map(|i| w(i) * obs[i]).sum::<f64>();
            let total = (0..n).map(w).sum::<f64>();
            let intercept = normal.inverse_cdf(positive / total);
            if !intercept.is_finite() {
                return Err("SDMFLOW_CALIBRATION_SINGULAR".into());
            }
            return Ok(Self {
                intercept,
                slope: 0.,
                samples: n,
                iterations: 0,
            });
        }
        let mut eta = (0..n)
            .map(|i| normal.inverse_cdf((w(i) * obs[i] + 0.5) / (1. + w(i))))
            .collect::<Vec<_>>();
        let mut previous = f64::INFINITY;
        for iteration in 1..=50 {
            let mut sums = [0.; 5];
            for i in 0..n {
                let p = normal.cdf(eta[i]).clamp(f64::EPSILON, 1. - f64::EPSILON);
                let density = normal.pdf(eta[i]).max(f64::EPSILON);
                let h = w(i) * density * density / (p * (1. - p));
                let response = eta[i] + (obs[i] - p) / density;
                sums[0] += h;
                sums[1] += h * x[i];
                sums[2] += h * x[i] * x[i];
                sums[3] += h * response;
                sums[4] += h * response * x[i];
            }
            let [sw, swx, swxx, swz, swzx] = sums;
            let variance = swxx - swx * swx / sw;
            if !variance.is_finite() || variance <= 1e-14 * sw {
                return Err("SDMFLOW_CALIBRATION_SINGULAR".into());
            }
            let slope = (swzx - swx * swz / sw) / variance;
            let intercept = (swz - slope * swx) / sw;
            let mut deviance = 0.;
            for i in 0..n {
                eta[i] = intercept + x[i] * slope;
                let sign = if obs[i] == 1. { 1. } else { -1. };
                deviance -= 2. * w(i) * normal.cdf(sign * eta[i]).max(f64::EPSILON).ln();
            }
            if (deviance - previous).abs() < 1e-8 * (0.1 + deviance)
                && slope.is_finite()
                && intercept.is_finite()
            {
                return Ok(Self {
                    intercept,
                    slope,
                    samples: n,
                    iterations: iteration,
                });
            }
            previous = deviance;
        }
        Err("SDMFLOW_CALIBRATION_NOT_CONVERGED".into())
    }

    pub fn predict(&self, raw: f64) -> f64 {
        if !(0. ..=1.).contains(&raw) {
            return f64::NAN;
        }
        Normal::new(0., 1.)
            .unwrap()
            .cdf(self.intercept + self.slope * raw)
    }
}

impl Fitted {
    pub fn calibrate(self, training: &TrainingData) -> Result<Self> {
        if matches!(self, Self::Calibrated { .. }) {
            return Err("SDMFLOW_ALREADY_CALIBRATED".into());
        }
        let raw = training
            .features
            .iter()
            .map(|x| self.predict(x))
            .collect::<Vec<_>>();
        let curve = Probit::fit(&training.labels, &raw, training.weights.as_deref())?;
        Ok(Self::Calibrated {
            fit: Box::new(self),
            curve,
        })
    }
}
