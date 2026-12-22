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
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Maxent {
    pub version: String,
    pub lambda_file: String,
    bounds: Vec<(f64, f64)>,
    terms: Vec<(Term, f64, f64, f64)>,
    offset: f64,
}
impl Maxent {
    pub fn parse(source: &str, n: usize) -> Result<Self> {
        if !(1..=256).contains(&n) || source.len() > 8 * 1024 * 1024 {
            return Err("SDMFLOW_BAD_LAMBDAS".into());
        }
        let mut bounds = vec![None; n];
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
        })
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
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
            };
            eta += beta * ((raw - a) / (b - a)).clamp(0., 1.);
        }
        -(-eta.exp()).exp_m1()
    }
}
