use crate::{
    evaluation::quantile,
    model_glm::{GlmConfig, GlmModel},
    model_trait::{SdmModel, TrainingData},
};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Envelope {
    pub limits: Vec<(f64, f64)>,
}
impl Envelope {
    pub fn new(presences: &[&[f64]], quant: f64) -> Result<Self> {
        if !(0. ..0.5).contains(&quant)
            || presences.is_empty()
            || presences[0].is_empty()
            || presences
                .iter()
                .any(|r| r.len() != presences[0].len() || r.iter().any(|v| !v.is_finite()))
        {
            return Err("SDMFLOW_INVALID_SRE".into());
        }
        let mut limits = vec![];
        for j in 0..presences[0].len() {
            let mut xs: Vec<_> = presences.iter().map(|r| r[j]).collect();
            xs.sort_by(f64::total_cmp);
            limits.push((quantile(&xs, quant), quantile(&xs, 1. - quant)));
        }
        Ok(Self { limits })
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        if x.len() != self.limits.len() {
            return f64::NAN;
        }
        f64::from(
            x.iter()
                .zip(&self.limits)
                .all(|(v, (a, b))| v >= a && v <= b),
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Standard {
    pub mean: Vec<f64>,
    pub sd: Vec<f64>,
}
impl Standard {
    pub fn learn(x: &[Vec<f64>]) -> Result<Self> {
        if x.is_empty()
            || x[0].is_empty()
            || x.iter()
                .any(|r| r.len() != x[0].len() || r.iter().any(|v| !v.is_finite()))
        {
            return Err("SDMFLOW_INVALID_FEATURES".into());
        }
        let mut mean = vec![0.; x[0].len()];
        let mut sd = mean.clone();
        for j in 0..mean.len() {
            mean[j] = x.iter().map(|r| r[j]).sum::<f64>() / x.len() as f64;
            sd[j] =
                (x.iter().map(|r| (r[j] - mean[j]).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
            if !sd[j].is_finite() || sd[j] <= 1e-12 {
                return Err(format!("SDMFLOW_CONSTANT_FEATURE: {}", j + 1));
            }
        }
        Ok(Self { mean, sd })
    }
    pub fn transform(&self, x: &[f64]) -> Vec<f64> {
        x.iter()
            .zip(self.mean.iter().zip(&self.sd))
            .map(|(&v, (&m, &s))| (v - m) / s)
            .collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Fitted {
    TunedGlm(Box<crate::design::TunedGlm>),
    Selected {
        selection: crate::screen::Selection,
        fit: Box<Fitted>,
    },
    Calibrated {
        fit: Box<Fitted>,
        curve: crate::calibration::Probit,
    },
    Expanded {
        encoding: crate::design::Encoding,
        fit: Box<Fitted>,
    },
    GLM {
        scale: Standard,
        model: GlmModel,
    },
    SRE(Envelope),
    Trees(crate::trees::Trees),
    VoteForest(crate::trees::VoteForest),
    RegressionForest(crate::trees::RegressionForest),
    Classifier(crate::outcomes::ClassTree),
    ClassBoost(crate::trees::ClassBoost),
    ClassNetwork(crate::net::Network),
    ClassForest {
        classes: usize,
        trees: Vec<crate::outcomes::ClassTree>,
    },
    OrdinalLink {
        regression: crate::splines::Spline,
        classes: usize,
    },
    Categories {
        ordered: bool,
        children: Vec<Fitted>,
    },
    ContinuousTrees {
        tree: crate::trees::Trees,
        bounded: bool,
    },
    RegressionNet {
        model: crate::net::Network,
        bounded: bool,
    },
    ContinuousNet {
        model: crate::net::Network,
        low: f64,
        high: f64,
    },
    Maxent(crate::maxent::Maxent),
    Spline(crate::splines::Spline),
    MaximumEntropy(crate::entropy::MaximumEntropy),
    Network(crate::net::Network),
}
impl Fitted {
    pub fn glm_selection(&self) -> Option<&crate::design::GlmSelection> {
        match self {
            Self::TunedGlm(m) => Some(&m.selection),
            Self::Selected { fit, .. }
            | Self::Expanded { fit, .. }
            | Self::Calibrated { fit, .. } => fit.glm_selection(),
            _ => None,
        }
    }
    pub fn learn(algo: &str, data: &TrainingData, alpha: f64, q: f64) -> Result<Self> {
        Self::configured(
            algo,
            data,
            alpha,
            q,
            &crate::trees::TreeOptions::default(),
            42,
        )
    }
    pub fn configured(
        algo: &str,
        data: &TrainingData,
        alpha: f64,
        q: f64,
        options: &crate::trees::TreeOptions,
        seed: u64,
    ) -> Result<Self> {
        Self::binary_options(algo, data, alpha, q, options, seed, &Default::default())
    }
    pub fn binary_options(
        algo: &str,
        data: &TrainingData,
        alpha: f64,
        q: f64,
        options: &crate::trees::TreeOptions,
        seed: u64,
        params: &crate::options::Parameters,
    ) -> Result<Self> {
        params.validate()?;
        let n = data.n_samples();
        if data
            .weights
            .as_ref()
            .is_some_and(|w| w.len() != n || w.iter().any(|&v| !v.is_finite() || v <= 0.))
            || data.n_features() == 0
            || data.features.len() != n
            || n < 2
            || data
                .features
                .iter()
                .any(|r| r.len() != data.n_features() || r.iter().any(|x| !x.is_finite()))
            || !data.labels.contains(&0.)
            || !data.labels.contains(&1.)
            || data.labels.iter().any(|&v| v != 0. && v != 1.)
        {
            return Err("SDMFLOW_INVALID_TRAINING".into());
        }
        match algo {
            "RF" | "RFd" if options.rf_reference => Ok(Self::VoteForest(
                crate::trees::VoteForest::train(data, 2, true, algo == "RFd", options, seed)?,
            )),
            "CTA" | "RF" | "RFd" | "GBM" | "XGBOOST" => Ok(Self::Trees(
                crate::trees::Trees::train(algo, data, options, seed)?,
            )),
            "GAM" | "MARS" | "FDA" => Ok(Self::Spline(crate::splines::Spline::fit(
                data,
                algo,
                params.penalty(algo),
            )?)),
            "MAXNET" => Ok(Self::MaximumEntropy(crate::entropy::MaximumEntropy::train(
                data, params,
            )?)),
            "ANN" | "DNN" => Ok(Self::Network(crate::net::Network::train(
                data,
                algo == "DNN",
                seed,
                params,
            )?)),
            "SRE" => {
                let presences = data
                    .features
                    .iter()
                    .zip(&data.labels)
                    .filter_map(|(r, &label)| (label == 1.).then_some(r.as_slice()))
                    .collect::<Vec<_>>();
                Ok(Self::SRE(Envelope::new(&presences, q)?))
            }
            "GLM" => {
                let scale = Standard::learn(&data.features)?;
                let x = TrainingData {
                    features: data.features.iter().map(|r| scale.transform(r)).collect(),
                    labels: data.labels.clone(),
                    weights: data.weights.clone(),
                    variable_names: data.variable_names.clone(),
                    fold_ids: None,
                };
                let mut model = GlmModel::new(&GlmConfig {
                    alpha,
                    max_iter: 150,
                    tol: 1e-8,
                });
                model.train(&x)?;
                Ok(Self::GLM { scale, model })
            }
            _ => Err(format!("SDMFLOW_UNSUPPORTED_MODEL: {algo}")),
        }
    }
    pub fn class_votes(&self, x: &[f64]) -> Option<Vec<usize>> {
        match self {
            Self::Selected { selection, fit } => {
                fit.class_votes(selection.project(x, &mut [0.; 24])?)
            }
            Self::Calibrated { fit, .. } => fit.class_votes(x),
            Self::Expanded { encoding, fit } => fit.class_votes(&encoding.transform(x).ok()?),
            Self::VoteForest(forest) => Some(forest.votes(x)?[..forest.classes()].to_vec()),
            _ => None,
        }
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        match self {
            Self::Selected { selection, fit } => selection
                .project(x, &mut [0.; 24])
                .map_or(f64::NAN, |row| fit.predict(row)),
            Self::Calibrated { fit, curve } => curve.predict(fit.predict(x)),
            Self::TunedGlm(m) => m.predict(x),
            Self::GLM { scale, model } => {
                if x.len() != scale.mean.len()
                    || x.len() != scale.sd.len()
                    || x.len() != model.coefficients.len()
                {
                    return f64::NAN;
                }
                let z = model.intercept
                    + x.iter()
                        .enumerate()
                        .map(|(j, &v)| model.coefficients[j] * (v - scale.mean[j]) / scale.sd[j])
                        .sum::<f64>();
                1. / (1. + (-z).exp())
            }
            Self::SRE(e) => e.predict(x),
            Self::Expanded { encoding, fit } => encoding
                .transform(x)
                .map_or(f64::NAN, |row| fit.predict(&row)),
            Self::Trees(t) => t.predict(x),
            Self::VoteForest(t) => t.predict(x),
            Self::RegressionForest(t) => t.predict(x),
            Self::Classifier(t) => t.predict(x) as f64,
            Self::ClassBoost(f) => f.predict(x),
            Self::ClassNetwork(f) => f.predict(x),
            Self::ClassForest { classes, trees } => {
                if !(2..=64).contains(classes) || trees.is_empty() {
                    return f64::NAN;
                }
                let mut votes = [0usize; 64];
                for t in trees {
                    let k = t.predict(x);
                    if k >= *classes {
                        return f64::NAN;
                    }
                    votes[k] += 1;
                }
                votes[..*classes]
                    .iter()
                    .enumerate()
                    .rev()
                    .max_by_key(|(_, v)| **v)
                    .unwrap()
                    .0 as f64
            }
            Self::OrdinalLink {
                regression,
                classes,
            } => {
                if *classes < 2 {
                    return f64::NAN;
                }
                regression
                    .predict(x)
                    .round_ties_even()
                    .clamp(1., *classes as f64)
                    - 1.
            }
            Self::ContinuousTrees { tree, bounded } => {
                let v = tree.predict(x).max(0.);
                if *bounded {
                    v.min(1.)
                } else {
                    v
                }
            }
            Self::RegressionNet { model, bounded } => model
                .predict(x)
                .clamp(0., if *bounded { 1. } else { f64::INFINITY }),
            Self::ContinuousNet { model, low, high } => low + (high - low) * model.predict(x),
            Self::Categories { ordered, children } => {
                let mut scores = Vec::with_capacity(children.len() + 1);
                let mut previous = 1f64;
                for fit in children {
                    let value = fit.predict(x);
                    if *ordered {
                        let v = value.min(previous);
                        scores.push(previous - v);
                        previous = v;
                    } else {
                        scores.push(value);
                    }
                }
                if *ordered {
                    scores.push(previous)
                }
                scores
                    .iter()
                    .enumerate()
                    .rev()
                    .max_by(|(_, a), (_, b)| a.total_cmp(b))
                    .map_or(f64::NAN, |(i, _)| i as f64)
            }
            Self::Maxent(m) => m.predict(x),
            Self::Spline(t) => t.predict(x),
            Self::MaximumEntropy(t) => t.predict(x),
            Self::Network(t) => t.predict(x),
        }
    }
}

impl Fitted {
    pub fn maxnet_coefficients(&self) -> Result<&[f64]> {
        match self {
            Self::MaximumEntropy(model) => Ok(model.coefficients()),
            Self::Selected { fit, .. }
            | Self::Expanded { fit, .. }
            | Self::Calibrated { fit, .. } => fit.maxnet_coefficients(),
            _ => Err("SDMFLOW_CHOICE_MAXNET: 仅支持原生 MAXNET".into()),
        }
    }

    pub fn maxnet_ncoef(&self) -> Result<usize> {
        Ok(self
            .maxnet_coefficients()?
            .iter()
            .filter(|&&b| b != 0.)
            .count())
    }

    pub fn maxnet_log_raw(&self, row: &[f64]) -> Result<f64> {
        let raw = match self {
            Self::MaximumEntropy(model) => model.log_raw(row),
            Self::Selected { selection, fit } => {
                let mut scratch = [0.; 24];
                let row = selection
                    .project(row, &mut scratch)
                    .ok_or("SDMFLOW_CHOICE_INPUT")?;
                return fit.maxnet_log_raw(row);
            }
            Self::Expanded { encoding, fit } => {
                return fit.maxnet_log_raw(&encoding.transform(row)?)
            }
            Self::Calibrated { fit, .. } => return fit.maxnet_log_raw(row),
            _ => return Err("SDMFLOW_CHOICE_MAXNET: 仅支持原生 MAXNET".into()),
        };
        if !raw.is_finite() {
            return Err("SDMFLOW_CHOICE_RAW: 原始对数强度无效".into());
        }
        Ok(raw)
    }
}
