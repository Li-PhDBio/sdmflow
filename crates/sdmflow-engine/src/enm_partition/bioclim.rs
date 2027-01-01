//! Continuous BIOCLIM fitted only to training occurrences.
use super::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bioclim {
    #[serde(deserialize_with = "checked_columns")]
    columns: Vec<Vec<f64>>,
}

impl Bioclim {
    pub fn fit(presences: &[&[f64]]) -> Result<Self> {
        if presences.len() < 2 || presences[0].is_empty() {
            return Err("SDMFLOW_BIOCLIM_TRAINING: 至少需要两条训练存在记录和一个连续变量".into());
        }
        let width = presences[0].len();
        if presences
            .iter()
            .any(|row| row.len() != width || row.iter().any(|v| !v.is_finite()))
        {
            return Err("SDMFLOW_BIOCLIM_DATA: 变量数量不一致或存在非有限值".into());
        }
        let mut columns = Vec::with_capacity(width);
        for j in 0..width {
            let mut column: Vec<_> = presences.iter().map(|row| row[j]).collect();
            column.sort_unstable_by(f64::total_cmp);
            columns.push(column);
        }
        Ok(Self { columns })
    }

    pub fn n_features(&self) -> usize {
        self.columns.len()
    }

    pub fn predict(&self, x: &[f64]) -> f64 {
        self.predict_tails(x, &[]).unwrap_or(f64::NAN)
    }

    /// 0 = both, -1 = low (penalize low values), 1 = high (penalize high values).
    /// An empty slice uses both tails. A single entry applies to every column.
    pub fn predict_tails(&self, x: &[f64], tails: &[i8]) -> Result<f64> {
        if x.len() != self.n_features() || x.iter().any(|v| !v.is_finite()) {
            return Err("SDMFLOW_BIOCLIM_PREDICT: 需要与训练变量对应的有限值".into());
        }
        if tails.len() > 1 && tails.len() != x.len() || tails.iter().any(|t| !(-1..=1).contains(t))
        {
            return Err("SDMFLOW_BIOCLIM_TAILS: 请指定一个或逐变量指定 -1、0、1".into());
        }
        let mut score = 1f64;
        for (i, (col, &value)) in self.columns.iter().zip(x).enumerate() {
            let tail = match tails {
                [] => 0,
                [tail] => *tail,
                _ => tails[i],
            };
            let below = col.partition_point(|&v| v < value);
            let through = col.partition_point(|&v| v <= value);
            let rank = (below as f64 + (through - below) as f64 * 0.5) / col.len() as f64;
            let support = match tail {
                -1 => rank,
                1 => 1. - rank,
                _ => rank.min(1. - rank),
            };
            score = score.min(2. * support);
        }
        Ok(score)
    }
}

fn checked_columns<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> std::result::Result<Vec<Vec<f64>>, D::Error> {
    let columns = Vec::<Vec<f64>>::deserialize(de)?;
    let n = columns.first().map_or(0, Vec::len);
    if n < 2
        || columns
            .iter()
            .any(|col| col.len() != n || !col.is_sorted() || col.iter().any(|v| !v.is_finite()))
    {
        return Err(serde::de::Error::custom("SDMFLOW_BIOCLIM_ARCHIVE"));
    }
    Ok(columns)
}
