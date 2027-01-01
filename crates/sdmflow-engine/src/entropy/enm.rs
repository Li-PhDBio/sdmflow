//! Dedicated ENMeval adapters. Keep historical model options and scales intact.
use super::{path, Feature, MaximumEntropy, TrainingData};
use crate::enm_partition::EnmInput;
type Result<T> = std::result::Result<T, String>;

impl MaximumEntropy {
    pub fn train_enm(
        data: &TrainingData,
        fc: &str,
        rm: f64,
        categorical: &[usize],
        add_presences: bool,
    ) -> Result<Self> {
        let input = EnmInput::new(data, fc, rm, categorical)?;
        path::fit(
            data,
            fc,
            rm,
            input.limits,
            Some(input.levels),
            add_presences,
        )
    }

    pub fn ncoef_enm(&self) -> usize {
        self.beta.iter().filter(|&&b| b != 0.).count()
    }

    pub fn coefficients_enm(&self) -> Vec<(String, f64)> {
        self.terms
            .iter()
            .zip(&self.beta)
            .filter(|(_, b)| **b != 0.)
            .map(|(f, &b)| (f.name(), b))
            .collect()
    }

    pub fn predict_enm(&self, x: &[f64], output: &str, clamp: bool) -> Result<f64> {
        let scale = self
            .enm
            .as_ref()
            .ok_or("SDMFLOW_MAXNET_ENM_SCALE: 旧归档缺少原始归一化参数")?;
        let ranges = self.feature_bounds.as_ref().ok_or("SDMFLOW_ENM_LAYOUT")?;
        scale.check(x, self.limits.len())?;
        if self.terms.len() != self.beta.len() || self.terms.len() != ranges.len() {
            return Err("SDMFLOW_ENM_LAYOUT".into());
        }
        let clipped: Vec<f64>;
        let row = if clamp {
            clipped = x
                .iter()
                .zip(&self.limits)
                .map(|(&v, &(lo, hi))| v.clamp(lo, hi))
                .collect();
            &clipped[..]
        } else {
            x
        };
        let mut linear = 0.;
        for ((term, &beta), &(lo, hi)) in self.terms.iter().zip(&self.beta).zip(ranges) {
            if beta == 0. {
                continue;
            }
            let value = term.value(row);
            linear += beta * if clamp { value.clamp(lo, hi) } else { value };
        }
        scale.response(linear, output, false)
    }
}

impl Feature {
    // predict.maxnet reconstructs knots from the fitted feature names, whose
    // numeric labels R prints at 15 significant digits. Fitting uses full precision.
    pub(super) fn prediction_knots(&mut self) -> Result<()> {
        let named = |value: f64| format!("{value:.14e}").parse::<f64>().unwrap_or(value);
        match self {
            Self::Threshold(_, t) => *t = named(*t),
            Self::Window(_, lo, hi) => {
                *lo = named(*lo);
                *hi = named(*hi);
                if *lo >= *hi {
                    return Err("SDMFLOW_MAXNET_PATH_FEATURE: 折线节点超出有效精度".into());
                }
            }
            _ => (),
        }
        Ok(())
    }

    fn name(&self) -> String {
        match self {
            Self::Linear(j) => format!("v{j}"),
            Self::Square(j) => format!("I(v{j}^2)"),
            Self::Product(i, j) => format!("v{i}:v{j}"),
            Self::Window(j, lo, hi) => format!("hinge(v{j}):{lo}:{hi}"),
            Self::Threshold(j, knot) => format!("thresholds(v{j}):{knot}"),
            Self::Category(j, v) => format!("categorical(v{j}):{v}"),
            Self::Hinge(j, k, forward) => format!("hinge(v{j}):{k}:{forward}"),
        }
    }
}
