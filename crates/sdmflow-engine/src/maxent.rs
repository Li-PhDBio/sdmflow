pub mod lambdas;
use crate::enm_partition::{profile::Scale, EnmInput};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Deserialize, Serialize)]
enum Term {
    Linear(usize),
    Product(usize, usize),
    Square(usize),
    Forward(usize),
    Reverse(usize),
    Threshold(usize, f64),
    Category(usize, f64),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VariableImportance {
    pub variable: usize,
    pub contribution: f64,
    pub permutation_importance: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Maxent {
    pub version: String,
    pub lambda_file: String,
    bounds: Vec<(f64, f64)>,
    terms: Vec<(Term, f64, f64, f64)>,
    offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    enm: Option<Scale>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    importance: Vec<VariableImportance>,
}
impl Maxent {
    pub fn parse(source: &str, n: usize) -> Result<Self> {
        Self::parse_model(source, n, None)
    }

    pub fn parse_enm(
        source: &str,
        input: EnmInput,
        importance: Vec<VariableImportance>,
    ) -> Result<Self> {
        let n = input.limits.len();
        if importance.len() != n
            || importance.iter().enumerate().any(|(j, v)| {
                v.variable != j
                    || !v.contribution.is_finite()
                    || !v.permutation_importance.is_finite()
            })
        {
            return Err("SDMFLOW_MAXENT_IMPORTANCE".into());
        }
        let mut model = Self::parse_model(source, n, Some(input))?;
        model.importance = importance;
        Ok(model)
    }

    fn parse_model(source: &str, n: usize, input: Option<EnmInput>) -> Result<Self> {
        if !(1..=256).contains(&n) || source.len() > 8 * 1024 * 1024 {
            return Err("SDMFLOW_BAD_LAMBDAS".into());
        }
        let mut bounds = vec![None; n];
        if let Some(data) = &input {
            for &(i, _) in &data.levels {
                // Categorical columns have no linear entry in a Java lambda file.
                bounds[i] = Some(data.limits[i]);
            }
        }
        let mut terms = Vec::new();
        let mut stats = [None; 4];
        let variable = |s: &str| {
            s.strip_prefix('v')
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|&i| i < n)
                .ok_or_else(|| format!("SDMFLOW_UNKNOWN_TERM: {s}"))
        };
        let number = |s: &str| {
            s.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or("SDMFLOW_INVALID_LAMBDA")
        };
        for row in source.lines().filter(|s| !s.trim().is_empty()) {
            let v: Vec<_> = row.split(',').map(str::trim).collect();
            match v.as_slice() {
                [name, value] => {
                    let index = match *name {
                        "linearPredictorNormalizer" => 0,
                        "densityNormalizer" => 1,
                        "numBackgroundPoints" => 2,
                        "entropy" => 3,
                        _ => return Err(format!("未知的 Maxent 常量 {name}")),
                    };
                    if stats[index].replace(number(value)?).is_some() {
                        return Err("SDMFLOW_DUPLICATE_NORMALIZER".into());
                    }
                }
                [name, beta, low, high] => {
                    let (b, a, z) = (number(beta)?, number(low)?, number(high)?);
                    if a >= z {
                        return Err("SDMFLOW_CONSTANT_MAXENT_FEATURE".into());
                    }
                    let t = if let Some(key) = name.strip_prefix('\'') {
                        Term::Forward(variable(key)?)
                    } else if let Some(key) = name.strip_prefix(char::from(96)) {
                        Term::Reverse(variable(key)?)
                    } else if let Some(key) = name.strip_suffix("^2") {
                        Term::Square(variable(key)?)
                    } else if let Some((u, v)) = name.split_once('*') {
                        Term::Product(variable(u)?, variable(v)?)
                    } else if let Some((key, value)) = name
                        .strip_prefix('(')
                        .and_then(|s| s.strip_suffix(')'))
                        .and_then(|s| s.split_once('='))
                    {
                        let j = variable(key)?;
                        let level = number(value)?;
                        let levels = input
                            .as_ref()
                            .and_then(|v| v.levels.iter().find(|(i, _)| *i == j))
                            .ok_or("SDMFLOW_MAXENT_CATEGORY")?;
                        if level.fract() != 0. || !(1. ..=levels.1.len() as f64).contains(&level) {
                            return Err("SDMFLOW_MAXENT_CATEGORY".into());
                        }
                        Term::Category(j, levels.1[level as usize - 1])
                    } else if let Some((value, key)) = name
                        .strip_prefix('(')
                        .and_then(|s| s.strip_suffix(')'))
                        .and_then(|s| s.split_once('<'))
                    {
                        Term::Threshold(variable(key)?, number(value)?)
                    } else {
                        let j = variable(name)?;
                        if bounds[j].replace((a, z)).is_some() {
                            return Err("SDMFLOW_DUPLICATE_LAMBDA".into());
                        }
                        Term::Linear(j)
                    };
                    if b != 0. {
                        terms.push((t, b, a, z))
                    }
                }
                _ => return Err("SDMFLOW_INVALID_LAMBDA".into()),
            }
        }
        let [Some(lp), Some(density), Some(count), Some(entropy)] = stats else {
            return Err("SDMFLOW_MISSING_NORMALIZER".into());
        };
        if density <= 0. || count <= 0. {
            return Err("SDMFLOW_BAD_NORMALIZER".into());
        }
        let limits = bounds
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or("SDMFLOW_MISSING_MAXENT_VARIABLE")?;
        Ok(Self {
            version: "3.4.4".into(),
            lambda_file: source.into(),
            bounds: limits,
            terms,
            offset: entropy - lp - density.ln(),
            enm: input.map(|input| Scale {
                alpha: -lp - density.ln(),
                entropy,
                levels: input.levels,
            }),
            importance: vec![],
        })
    }

    pub fn ncoef_enm(&self) -> usize {
        self.terms.len()
    }

    pub fn coefficients_enm(&self) -> Vec<(String, f64)> {
        self.terms
            .iter()
            .map(|(term, beta, lo, hi)| {
                let name = match term {
                    Term::Linear(i) => format!("v{i}"),
                    Term::Square(i) => format!("v{i}^2"),
                    Term::Product(i, j) => format!("v{i}*v{j}"),
                    Term::Category(i, v) => format!("(v{i}={v})"),
                    Term::Threshold(i, t) => format!("({t}<v{i})"),
                    Term::Forward(i) => format!("hinge(v{i}):{lo}:{hi}"),
                    Term::Reverse(i) => format!("reverse(v{i}):{lo}:{hi}"),
                };
                (name, *beta)
            })
            .collect()
    }

    pub fn importance_enm(&self) -> Option<&[VariableImportance]> {
        (!self.importance.is_empty()).then_some(self.importance.as_slice())
    }

    pub fn predict_enm(&self, x: &[f64], output: &str, clamp: bool) -> Result<f64> {
        let scale = self
            .enm
            .as_ref()
            .ok_or("SDMFLOW_MAXENT_ENM_SCALE: 请使用 ENMeval 拟合接口")?;
        scale.check(x, self.bounds.len())?;
        let at = |i: usize| {
            if clamp {
                x[i].clamp(self.bounds[i].0, self.bounds[i].1)
            } else {
                x[i]
            }
        };
        let mut linear = 0.;
        for (t, beta, a, b) in &self.terms {
            let v = match *t {
                Term::Linear(j) => (x[j] - a) / (b - a),
                Term::Square(j) => (at(j) * at(j) - a) / (b - a),
                Term::Product(i, j) => (at(i) * at(j) - a) / (b - a),
                Term::Forward(j) => ((x[j] - a) / (b - a)).max(0.),
                Term::Reverse(j) => ((b - x[j]) / (b - a)).max(0.),
                Term::Threshold(j, k) => f64::from(x[j] >= k),
                Term::Category(j, k) => f64::from(x[j] == k),
            };
            linear += beta * if clamp { v.clamp(0., 1.) } else { v };
        }
        scale.response(linear, output, true)
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        if self.enm.is_some() {
            return self.predict_enm(x, "cloglog", true).unwrap_or(f64::NAN);
        }
        if x.len() != self.bounds.len() || x.iter().any(|v| !v.is_finite()) {
            return f64::NAN;
        }
        let at = |i: usize| x[i].clamp(self.bounds[i].0, self.bounds[i].1);
        let mut eta = self.offset;
        for (term, beta, a, b) in &self.terms {
            let raw = match *term {
                Term::Forward(j) | Term::Linear(j) => at(j),
                Term::Reverse(j) => b + a - at(j),
                Term::Square(j) => at(j).powi(2),
                Term::Product(i, j) => at(i) * at(j),
                Term::Threshold(j, t) => f64::from(at(j) > t),
                Term::Category(j, t) => f64::from(x[j] == t),
            };
            eta += beta * ((raw - a) / (b - a)).clamp(0., 1.);
        }
        -(-eta.exp()).exp_m1()
    }
}
