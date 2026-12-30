//! Weighted binomial L1 path. Solve each IRLS subproblem by coordinate descent.
//! The feature matrix is centered but deliberately not scaled. Use a strong
//! candidate set, then recheck all omitted columns against the KKT inequality.
use super::dot;

pub(super) const LIMIT: usize = 100_000;
pub(super) const STEPS: usize = 200;
pub(super) const TOL: f64 = 1e-7;

pub(super) struct Solution {
    pub beta: Vec<f64>,
    pub passes: usize,
    pub relative_step: f64,
}
struct Fit<'a> {
    columns: &'a [Vec<f64>],
    labels: &'a [f64],
    weights: &'a [f64],
    l1: &'a [f64],
    beta: Vec<f64>,
    intercept: f64,
    residual: Vec<f64>,
    curvature: Vec<f64>,
    mass: f64,
    diagonal: Vec<f64>,
    gradient: Vec<f64>,
    allowed: Vec<bool>,
    active: Vec<usize>,
    entered: Vec<bool>,
    passes: usize,
    deviance: f64,
}
impl<'a> Fit<'a> {
    fn start(
        columns: &'a [Vec<f64>],
        labels: &'a [f64],
        weights: &'a [f64],
        l1: &'a [f64],
    ) -> Self {
        let p = columns.len();
        let mean = dot(weights, labels);
        let intercept = (mean / (1. - mean)).ln();
        let mass = mean * (1. - mean);
        let residual: Vec<_> = weights
            .iter()
            .zip(labels)
            .map(|(w, y)| w * (y - mean))
            .collect();
        let gradient = columns.iter().map(|x| dot(x, &residual).abs()).collect();
        Self {
            columns,
            labels,
            weights,
            l1,
            beta: vec![0.; p],
            intercept,
            residual,
            curvature: weights.iter().map(|w| w * mass).collect(),
            mass,
            diagonal: vec![0.; p],
            gradient,
            allowed: vec![false; p],
            active: vec![],
            entered: vec![false; p],
            passes: 0,
            deviance: -mean * intercept - (1. - mean).ln(),
        }
    }
    fn allow(&mut self, level: f64) {
        for j in 0..self.beta.len() {
            self.allowed[j] |= self.gradient[j] > level * self.l1[j];
        }
    }
    fn diagonal(&mut self) {
        for (j, col) in self.columns.iter().enumerate() {
            if self.allowed[j] {
                self.diagonal[j] = col
                    .iter()
                    .zip(&self.curvature)
                    .map(|(x, v)| v * (x * x))
                    .sum();
            }
        }
    }
    fn coordinate(&mut self, j: usize, lambda: f64) -> f64 {
        let h = self.diagonal[j];
        if h <= 0. {
            return 0.;
        }
        let x = &self.columns[j];
        let z = dot(x, &self.residual) + h * self.beta[j];
        let coef = z.signum() * (z.abs() - lambda * self.l1[j]).max(0.) / h;
        let diff = coef - self.beta[j];
        if diff == 0. {
            return 0.;
        }
        if !self.entered[j] {
            self.entered[j] = true;
            self.active.push(j);
        }
        self.beta[j] = coef;
        for ((r, &v), &x) in self.residual.iter_mut().zip(&self.curvature).zip(x) {
            *r -= diff * v * x;
        }
        h * (diff * diff)
    }
    fn sweep(&mut self, lambda: f64, active_only: bool) -> Result<f64, String> {
        self.passes += 1;
        if self.passes > LIMIT {
            return Err("SDMFLOW_MAXNET_PATH_LIMIT: 正则化路径未在 100000 次坐标扫描内完成".into());
        }
        let mut change: f64 = 0.;
        if active_only {
            for k in 0..self.active.len() {
                change = change.max(self.coordinate(self.active[k], lambda));
            }
        } else {
            for j in 0..self.columns.len() {
                if self.allowed[j] {
                    change = change.max(self.coordinate(j, lambda))
                }
            }
        }
        let diff = self.residual.iter().sum::<f64>() / self.mass;
        self.intercept += diff;
        for (r, v) in self.residual.iter_mut().zip(&self.curvature) {
            *r -= diff * v
        }
        Ok(change.max(self.mass * diff * diff))
    }
    fn quadratic(&mut self, lambda: f64) -> Result<(), String> {
        self.diagonal();
        let eps = TOL * self.deviance;
        while self.sweep(lambda, false)? >= eps {
            while self.sweep(lambda, true)? >= eps {}
        }
        Ok(())
    }
    fn update(&mut self) -> Result<(), String> {
        let cap = (1.0e8_f64 - 1.).ln();
        self.mass = 0.;
        for i in 0..self.labels.len() {
            let z = self.intercept
                + self
                    .active
                    .iter()
                    .map(|&j| self.columns[j][i] * self.beta[j])
                    .sum::<f64>();
            let p = if z < -cap {
                0.
            } else if z > cap {
                1.
            } else {
                1. / (1. + (-z).exp())
            };
            let w = self.weights[i];
            self.residual[i] = w * (self.labels[i] - p);
            self.curvature[i] = w * p * (1. - p);
            self.mass += self.curvature[i];
        }
        if !self.mass.is_finite() || self.mass <= 1e-8 {
            return Err("SDMFLOW_MAXNET_PATH_SATURATED: 二项路径饱和，无法核实剩余惩罚强度".into());
        }
        Ok(())
    }
    fn admits_more(&mut self, lambda: f64) -> bool {
        let mut added = false;
        for (j, x) in self.columns.iter().enumerate() {
            if self.allowed[j] {
                continue;
            }
            let slope = dot(x, &self.residual).abs();
            self.gradient[j] = slope;
            if slope > lambda * self.l1[j] {
                self.allowed[j] = true;
                added = true;
            }
        }
        added
    }
    fn level(&mut self, lambda: f64) -> Result<f64, String> {
        loop {
            let old = self.beta.clone();
            let bias = self.intercept;
            self.quadratic(lambda)?;
            self.update()?;
            let initial = self.mass * (self.intercept - bias).powi(2);
            let largest = self
                .active
                .iter()
                .map(|&j| self.diagonal[j] * (self.beta[j] - old[j]).powi(2))
                .fold(initial, f64::max);
            if largest < TOL * self.deviance && !self.admits_more(lambda) {
                return Ok(largest / self.deviance);
            }
        }
    }
}
pub(super) fn solve(
    columns: &[Vec<f64>],
    labels: &[f64],
    weights: &[f64],
    l1: &[f64],
) -> Result<Solution, String> {
    let mut fit = Fit::start(columns, labels, weights, l1);
    if !(fit.deviance > 0. && fit.deviance.is_finite()) {
        return Err("SDMFLOW_MAXNET_PATH_COVERAGE".into());
    }
    let mut last = 0.;
    let mut step = 0.;
    for n in 0..STEPS {
        let lambda = 10_f64.powf(4. - 4. * n as f64 / (STEPS - 1) as f64);
        fit.allow(2. * lambda - last);
        step = fit.level(lambda)?;
        last = lambda;
    }
    Ok(Solution {
        beta: fit.beta,
        passes: fit.passes,
        relative_step: step,
    })
}
