//! Balanced crossed GCM × SDM population decomposition. No replicate error term.
use super::*;

pub(super) const TOL: f64 = 1e-10;
pub(super) const OUTPUT_TOL: f64 = 8. * f32::EPSILON as f64;

pub(super) fn decompose(values: &[f64], ng: usize, ns: usize) -> [f64; 5] {
    let mut g = [0.; MAX_GCM];
    let mut s = [0.; MAX_SDM];
    let mut sum = 0.;
    let shift = values[0];
    let n = values.len() as f64;
    for (k, v) in values.iter().enumerate() {
        let centered = v - shift;
        sum += centered;
        g[k / ns] += centered;
        s[k % ns] += centered;
    }
    let mean = sum / n;
    for v in &mut g[..ng] {
        *v = *v / ns as f64 - mean;
    }
    for v in &mut s[..ns] {
        *v = *v / ng as f64 - mean;
    }
    let mut total = 0.;
    let mut interaction = 0.;
    for (k, v) in values.iter().enumerate() {
        let delta = (v - shift) - mean;
        total += delta * delta;
        interaction += (delta - g[k / ns] - s[k % ns]).powi(2);
    }
    let ms = |a: &[f64]| a.iter().map(|v| v * v).sum::<f64>() / a.len() as f64;
    [
        mean + shift,
        total / n,
        ms(&g[..ng]),
        ms(&s[..ns]),
        interaction / n,
    ]
}

fn closure(v: &[f64; 5]) -> f64 {
    (v[1] - v[2] - v[3] - v[4]).abs()
}

#[derive(Default)]
pub(super) struct Summary {
    pub common: u64,
    pub zeros: u64,
    pub area: f64,
    weighted: [f64; 5],
    pub max_error: f64,
    pub stored_error: f64,
}

impl Summary {
    pub fn observe(&mut self, raw: [f64; 5], area: f64) -> Result<[f32; 9]> {
        let error = closure(&raw);
        if !error.is_finite() || error > TOL * raw[1] {
            return Err("SDMFLOW_CLIMATE_CLOSURE: 双因素方差分量加和不等于总体方差".into());
        }
        let stored = raw.map(|x| x as f32);
        if stored.iter().any(|x| !x.is_finite() || *x == NODATA) || (raw[1] > 0. && stored[1] == 0.)
        {
            return Err("SDMFLOW_CLIMATE_PRECISION: 分量超出可表达的 Float32 范围".into());
        }
        let projected = closure(&stored.map(f64::from));
        if projected > OUTPUT_TOL * raw[1].max(f32::MIN_POSITIVE as f64) {
            return Err("SDMFLOW_CLIMATE_CLOSURE: 栅格舍入误差超过容差".into());
        }
        self.max_error = self.max_error.max(error);
        self.stored_error = self.stored_error.max(projected);
        self.common += 1;
        self.area += area;
        for (acc, v) in self.weighted.iter_mut().zip(raw) {
            *acc += area * v;
        }
        let mut out = [NODATA; 9];
        out[..5].copy_from_slice(&stored);
        if raw[1] == 0. {
            self.zeros += 1;
            out[8] = 1.;
        } else {
            out[8] = 0.;
            for i in 0..3 {
                out[i + 5] = (raw[i + 2] / raw[1]).min(1.) as f32;
            }
        }
        Ok(out)
    }

    pub fn averages(&self) -> Result<[f64; 5]> {
        if self.common == 0 || self.area <= 0. {
            return Err("SDMFLOW_CLIMATE_EMPTY: 组合间没有共同有效像元".into());
        }
        let means = self.weighted.map(|v| v / self.area);
        if closure(&means) > means[1] * TOL {
            return Err("SDMFLOW_CLIMATE_CLOSURE: 面积加权分量加和超出容差".into());
        }
        Ok(means)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pure_cross_and_additive_effects_are_distinct() {
        assert_eq!(
            decompose(&[0., 1., 1., 0.], 2, 2),
            [0.5, 0.25, 0., 0., 0.25]
        );
        assert_eq!(decompose(&[1., 3., 5., 7.], 2, 2), [4., 5., 4., 1., 0.]);
        assert_eq!(decompose(&[10.; 6], 3, 2), [10., 0., 0., 0., 0.]);
    }
}
