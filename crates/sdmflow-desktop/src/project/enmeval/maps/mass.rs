//! Online log-sum-exp; preserving the shift separately also keeps comparable
//! probabilities when a common model offset is much larger than the log sum.
#[derive(Clone, Copy, Default)]
pub(super) struct Mass {
    pub(super) cells: u64,
    peak: f64,
    relative: f64,
}
impl Mass {
    pub(super) fn add(&mut self, log: f64) -> Result<(), String> {
        if log.is_nan() || log == f64::INFINITY {
            return Err("SDMFLOW_ENM_DENSITY: 原始强度的对数不是有效数值".into());
        }
        self.cells += 1;
        if log == f64::NEG_INFINITY {
            return Ok(());
        }
        if self.relative == 0. {
            self.peak = log;
            self.relative = 1.;
        } else if log > self.peak {
            self.relative = self.relative * (self.peak - log).exp() + 1.;
            self.peak = log;
        } else {
            self.relative += (log - self.peak).exp();
        }
        Ok(())
    }
    pub(super) fn log_total(&self) -> Option<f64> {
        (self.relative > 0.).then(|| self.peak + self.relative.ln())
    }
    pub(super) fn probability(&self, log: f64) -> f64 {
        (log - self.peak).exp() / self.relative
    }
}
