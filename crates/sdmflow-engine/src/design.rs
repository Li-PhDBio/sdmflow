use crate::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
mod stepwise;
use serde::{Deserialize, Serialize};
pub use stepwise::{GlmSelection, TunedGlm};
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Axis {
    Numeric(usize),
    Factor(usize, f64),
}
impl Axis {
    fn value(&self, row: &[f64]) -> f64 {
        match *self {
            Self::Numeric(j) => row[j],
            Self::Factor(j, k) => f64::from(row[j] == k),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Encoding {
    dimension: usize,
    pub names: Vec<String>,
    levels: Vec<(usize, Vec<f64>)>,
    terms: Vec<Vec<Axis>>,
}

impl Encoding {
    pub fn fit(
        x: &[Vec<f64>],
        names: &[String],
        factor: &[String],
        formula: &str,
        interactions: usize,
    ) -> Result<Self> {
        let powers = match formula {
            "simple" | "s_smoother" => 1,
            "quadratic" => 2,
            "polynomial" => 3,
            _ => return Err("SDMFLOW_FORMULA".into()),
        };
        if x.is_empty()
            || names.is_empty()
            || names.len() > 64
            || interactions > 2
            || factor.iter().any(|n| !names.contains(n))
            || x.iter()
                .any(|v| v.len() != names.len() || v.iter().any(|f| !f.is_finite()))
        {
            return Err("SDMFLOW_BAD_DESIGN".into());
        }
        let mut result = Self {
            dimension: names.len(),
            names: vec![],
            levels: vec![],
            terms: vec![],
        };
        let mut main = Vec::new();
        for (i, n) in names.iter().enumerate() {
            if factor.contains(n) {
                let mut codes = x.iter().map(|r| r[i]).collect::<Vec<_>>();
                codes.sort_by(f64::total_cmp);
                codes.dedup();
                if !(2..=32).contains(&codes.len()) || codes.iter().any(|v| v.fract() != 0.) {
                    return Err(format!("SDMFLOW_BAD_FACTOR: {n}"));
                }
                let mut cols = vec![];
                for &v in &codes[1..] {
                    let name = format!("{n}[{v}]");
                    let atom = Axis::Factor(i, v);
                    result.names.push(name.clone());
                    result.terms.push(vec![atom.clone()]);
                    cols.push((name, atom))
                }
                result.levels.push((i, codes));
                main.push(cols);
            } else {
                main.push(vec![(n.to_string(), Axis::Numeric(i))]);
                for power in 1..=powers {
                    result.names.push(if power == 1 {
                        n.to_string()
                    } else {
                        format!("{n}^{power}")
                    });
                    result.terms.push(vec![Axis::Numeric(i); power]);
                }
            }
        }
        if interactions > 0 {
            for i in 0..main.len() {
                for j in i + 1..main.len() {
                    for (a, ax) in &main[i] {
                        for (b, bx) in &main[j] {
                            result.names.push(format!("{a}:{b}"));
                            result.terms.push(vec![ax.clone(), bx.clone()]);
                            if interactions == 2 {
                                for more in &main[j + 1..] {
                                    for (c, cx) in more {
                                        result.names.push(format!("{a}:{b}:{c}"));
                                        result.terms.push(vec![ax.clone(), bx.clone(), cx.clone()]);
                                    }
                                }
                            }
                            if result.terms.len() > 256 {
                                return Err("SDMFLOW_DESIGN_LIMIT".into());
                            }
                        }
                    }
                }
            }
        }
        if result.terms.len() > 256 || result.terms.len() * x.len() > 10_000_000 {
            return Err("SDMFLOW_DESIGN_LIMIT".into());
        }
        Ok(result)
    }
    pub fn transform(&self, row: &[f64]) -> Result<Vec<f64>> {
        if row.len() != self.dimension
            || row.iter().any(|v| !v.is_finite())
            || self
                .levels
                .iter()
                .any(|(i, levels)| !levels.contains(&row[*i]))
        {
            return Err("SDMFLOW_UNKNOWN_FACTOR_LEVEL".into());
        }
        let x = self
            .terms
            .iter()
            .map(|term| term.iter().map(|a| a.value(row)).product::<f64>())
            .collect::<Vec<_>>();
        if x.iter().any(|v| !v.is_finite()) {
            return Err("SDMFLOW_FEATURE_OVERFLOW".into());
        }
        Ok(x)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn fit(
    algo: &str,
    data: &TrainingData,
    family: &str,
    alpha: f64,
    quantile: f64,
    tree: &TreeOptions,
    seed: u64,
    formula: &str,
    interactions: usize,
    categorical: &[String],
    parameters: &crate::options::Parameters,
) -> Result<Fitted> {
    if algo == "GLM" {
        if let Some(rule) = &parameters.glm_tuning {
            let fit = TunedGlm::fit(data, family, formula, interactions, categorical, rule)?;
            return Ok(Fitted::TunedGlm(Box::new(fit)));
        }
    }
    let basis = if algo == "GLM" { formula } else { "simple" };
    let backend = if basis == "s_smoother" { "GAM" } else { algo };
    let binary = matches!(family, "presence" | "binary");
    let train = |d| {
        if binary {
            Fitted::binary_options(backend, d, alpha, quantile, tree, seed, parameters)
        } else {
            Fitted::other_options(backend, d, family, alpha, tree, seed, parameters)
        }
    };
    if categorical.is_empty()
        && (basis == "simple" || basis == "s_smoother")
        && (interactions == 0 || algo != "GLM")
    {
        return train(data);
    }
    let encoding = Encoding::fit(
        &data.features,
        &data.variable_names,
        categorical,
        basis,
        if algo == "GLM" { interactions } else { 0 },
    )?;
    let expanded = TrainingData {
        variable_names: encoding.names.clone(),
        features: data
            .features
            .iter()
            .map(|v| encoding.transform(v))
            .collect::<Result<Vec<_>>>()?,
        labels: data.labels.clone(),
        weights: data.weights.clone(),
        fold_ids: None,
    };
    let fitted = train(&expanded)?;
    Ok(Fitted::Expanded {
        encoding,
        fit: Box::new(fitted),
    })
}
