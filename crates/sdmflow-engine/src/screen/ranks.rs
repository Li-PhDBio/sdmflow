//! Average ranks within the current training subset. Original values are never changed.
use super::{DMatrix, Result};

pub(super) struct Ranks {
    columns: Vec<Vec<f64>>,
    rows: usize,
}

impl Ranks {
    pub fn new(width: usize) -> Self {
        Self {
            columns: vec![Vec::new(); width],
            rows: 0,
        }
    }
    pub fn observe(&mut self, row: &[f64], categorical: &[bool]) -> Result<()> {
        self.rows += 1;
        if self.rows.saturating_mul(row.len()) > 24_000_000 {
            return Err(
                "SDMFLOW_SCREEN_MEMORY: Spearman 单个训练子集的行列乘积不能超过 2400 万".into(),
            );
        }
        for ((col, &x), &skip) in self.columns.iter_mut().zip(row).zip(categorical) {
            if !skip {
                col.push(x)
            }
        }
        Ok(())
    }
    pub fn correlations(mut self) -> DMatrix<f64> {
        let d = self.columns.len();
        let mut rho = DMatrix::identity(d, d);
        for col in &mut self.columns {
            normalize(col)
        }
        for j in 0..d {
            for k in 0..j {
                let r = self.columns[j]
                    .iter()
                    .zip(&self.columns[k])
                    .map(|(a, b)| a * b)
                    .sum::<f64>();
                let r = if 1. - r.abs() < 64. * f64::EPSILON {
                    r.signum()
                } else {
                    r
                };
                rho[(j, k)] = r;
                rho[(k, j)] = r;
            }
        }
        rho
    }
}
fn normalize(col: &mut [f64]) {
    if col.is_empty() {
        return;
    }
    let mut index: Vec<_> = (0..col.len()).collect();
    index.sort_unstable_by(|&a, &b| col[a].total_cmp(&col[b]));
    let mut left = 0;
    let mut sumsq = 0.;
    while left < index.len() {
        let mut end = left + 1;
        while end < index.len() && col[index[left]] == col[index[end]] {
            end += 1
        }
        let centered = (left as f64 + end as f64 - col.len() as f64) * 0.5;
        for &i in &index[left..end] {
            col[i] = centered;
        }
        sumsq += centered * centered * (end - left) as f64;
        left = end;
    }
    let norm = sumsq.sqrt();
    if norm > 0. {
        for rank in col {
            *rank /= norm
        }
    }
}
