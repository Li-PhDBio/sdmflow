//! Data-only inspection of Maxent text. No expression parsing, evaluation,
//! external files or model execution is involved.
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Feature {
    pub feature: String,
    pub var: String,
    pub lambda: f64,
    pub min: f64,
    pub max: f64,
    #[serde(rename = "type")]
    pub kind: &'static str,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Parsed {
    pub lambdas: Vec<Feature>,
    pub linear_predictor_normalizer: f64,
    pub density_normalizer: f64,
    pub num_background_points: u64,
    pub entropy: f64,
}
type Result<T> = std::result::Result<T, String>;
fn number(s: &str) -> Result<f64> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| "SDMFLOW_INVALID_LAMBDA: 权重、范围和常量必须为有限数值".into())
}
fn name(s: &str) -> Result<&str> {
    if s.is_empty()
        || s.len() > 512
        || s.starts_with(['-', '+', '@', '='])
        || s.chars()
            .any(|c| c.is_control() || !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.' | ' '))
    {
        return Err("SDMFLOW_INVALID_LAMBDA: 变量名无效".into());
    }
    Ok(s)
}
fn feature(s: &str) -> Result<(String, String, &'static str)> {
    if let Some(v) = s.strip_prefix('\'') {
        return Ok((s.into(), name(v)?.into(), "forward_hinge"));
    }
    if let Some(v) = s.strip_prefix(char::from(96)) {
        return Ok((s.into(), name(v)?.into(), "reverse_hinge"));
    }
    if let Some(v) = s.strip_suffix("^2") {
        return Ok((s.into(), name(v)?.into(), "quadratic"));
    }
    if let Some((a, b)) = s.split_once('*') {
        return Ok((s.into(), format!("{},{}", name(a)?, name(b)?), "product"));
    }
    if let Some(expr) = s.strip_prefix('(').and_then(|v| v.strip_suffix(')')) {
        if let Some((v, k)) = expr.split_once('=') {
            if k.is_empty()
                || k.chars()
                    .any(|c| c.is_control() || matches!(c, '=' | '(' | ')'))
            {
                return Err("SDMFLOW_INVALID_LAMBDA".into());
            }
            return Ok((format!("({v}=={k})"), name(v)?.into(), "categorical"));
        }
        if let Some((t, v)) = expr.split_once('<') {
            number(t)?;
            return Ok((format!("({t}<={v})"), name(v)?.into(), "threshold"));
        }
    }
    Ok((s.into(), name(s)?.into(), "linear"))
}

pub fn parse(text: &str) -> Result<Parsed> {
    if text.len() > 8 * 1024 * 1024 {
        return Err("SDMFLOW_LAMBDA_LIMIT".into());
    }
    let mut lambdas = Vec::new();
    let mut constants = [None; 4];
    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if line.len() > 2048 || lambdas.len() > 100000 {
            return Err("SDMFLOW_LAMBDA_LIMIT".into());
        }
        let cells = line.split(',').map(str::trim).collect::<Vec<_>>();
        match cells.as_slice() {
            [key, value] => {
                let j = match *key {
                    "linearPredictorNormalizer" => 0,
                    "densityNormalizer" => 1,
                    "numBackgroundPoints" => 2,
                    "entropy" => 3,
                    _ => return Err("SDMFLOW_LAMBDA_META: 未知的归一化常量".into()),
                };
                if constants[j].replace(number(value)?).is_some() {
                    return Err("SDMFLOW_DUPLICATE_NORMALIZER".into());
                }
            }
            [expr, weight, min, max] => {
                let (feature, var, kind) = feature(expr)?;
                let (min, max) = (number(min)?, number(max)?);
                if min > max {
                    return Err("SDMFLOW_INVALID_LAMBDA: 最大值小于最小值".into());
                }
                lambdas.push(Feature {
                    feature,
                    var,
                    kind,
                    lambda: number(weight)?,
                    min,
                    max,
                });
            }
            _ => {
                return Err(
                    "SDMFLOW_INVALID_LAMBDA: 需要 Maxent 文本中的两列常量行或四列特征行".into(),
                )
            }
        }
    }
    let [Some(linear_predictor_normalizer), Some(density_normalizer), Some(count), Some(entropy)] =
        constants
    else {
        return Err("SDMFLOW_MISSING_NORMALIZER".into());
    };
    if lambdas.is_empty()
        || density_normalizer <= 0.
        || count.fract() != 0.
        || !(1. ..=9_007_199_254_740_991.).contains(&count)
    {
        return Err("SDMFLOW_BAD_NORMALIZER: 缺少特征或背景常量无效".into());
    }
    Ok(Parsed {
        lambdas,
        linear_predictor_normalizer,
        density_normalizer,
        num_background_points: count as u64,
        entropy,
    })
}
