use super::{Operation, Request, Result, Stat};
use crate::evaluation;
use std::collections::{BTreeMap, BTreeSet};

const CLASS: &[&str] = &["Accuracy", "Precision", "Recall", "F1"];
const NUMERIC: &[&str] = &["RMSE", "MAE", "MSE", "Max_error", "Rsquared", "Rsquared_aj"];

pub(super) fn handles(key: &str) -> bool {
    CLASS.contains(&key) || NUMERIC.contains(&key)
}

fn code(v: f64) -> Result<i64> {
    if v.fract() != 0. || v.abs() > 9_007_199_254_740_991. {
        return Err("SDMFLOW_STATS_LEVEL: 类别需要精确整数编码".into());
    }
    Ok(v as i64)
}

fn factors(req: &Request, y: &[f64], x: &[f64]) -> Result<evaluation::Measures> {
    let declared: BTreeSet<i64> = if req.levels.is_empty() {
        req.obs
            .iter()
            .flatten()
            .copied()
            .filter(|v| v.is_finite())
            .map(code)
            .collect::<Result<_>>()?
    } else {
        let keys: BTreeSet<_> = req.levels.iter().copied().collect();
        if keys.len() != req.levels.len()
            || keys
                .iter()
                .any(|v| v.unsigned_abs() > 9_007_199_254_740_991)
        {
            return Err("SDMFLOW_STATS_LEVELS: 类别编码重复或超出精度".into());
        }
        keys
    };
    let k = declared.len();
    let idx: BTreeMap<_, _> = declared
        .into_iter()
        .enumerate()
        .map(|(i, label)| (label, i))
        .collect();
    let convert = |v: &[f64]| {
        v.iter()
            .map(|&s| {
                idx.get(&code(s)?)
                    .copied()
                    .ok_or_else(|| format!("SDMFLOW_STATS_LEVEL: 未声明的类别 {s}"))
            })
            .collect::<Result<Vec<_>>>()
    };
    let (y, x) = (convert(y)?, convert(x)?);
    if k == 1 {
        return Ok(CLASS.iter().map(|&m| (m.into(), Some(1.))).collect());
    }
    evaluation::classes(&y, &x, k)
}

pub(super) fn calculate(
    req: &Request,
    keys: &[&str],
    y: &[f64],
    x: &[f64],
    warnings: &mut Vec<String>,
) -> Result<Vec<Stat>> {
    let mut values = evaluation::Measures::new();
    let missing = req.operation == Operation::CalculateStatAbun && y.len() < req.obs.len();
    if keys.iter().any(|k| NUMERIC.contains(k)) {
        values = evaluation::numeric(y, x, req.k.unwrap_or(0))?;
        if keys.contains(&"Rsquared_aj") {
            let k = req
                .k
                .ok_or("SDMFLOW_STATS_K: Rsquared_aj 需要指定环境变量数 k")?;
            if k >= y.len() - 1 {
                warnings.push("调整后 R² 的残差自由度非正，按原公式报告，不能作常规解释。".into());
                let adjusted = values["Rsquared"].map(|r| {
                    1. - (1. - r) * (y.len() - 1) as f64 / (y.len() as f64 - k as f64 - 1.)
                });
                values.insert("Rsquared_aj".into(), adjusted);
            }
        }
    }
    if keys.iter().any(|k| CLASS.contains(k)) {
        values.extend(factors(req, y, x)?);
    }
    Ok(keys
        .iter()
        .filter_map(|&k| {
            if !handles(k) {
                return None;
            }
            Some(if missing && k != "Max_error" {
                Stat::missing(k, "missing_input")
            } else {
                Stat::new(k, values[k])
            })
        })
        .collect())
}
