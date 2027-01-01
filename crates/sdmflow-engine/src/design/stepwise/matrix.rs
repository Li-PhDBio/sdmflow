//! A formula term may own several design columns (treatment-coded factors).
use super::super::{Axis, Encoding, Result};
use crate::model_trait::TrainingData;

const MAX_COLUMNS: usize = 96;

#[derive(Debug)]
pub(super) struct Group {
    pub name: String,
    pub atoms: Vec<usize>,
    pub columns: std::ops::Range<usize>,
}

pub(super) struct Scope {
    encoding: Encoding,
    pub groups: Vec<Group>,
    pub columns: Vec<Vec<f64>>,
    pub centers: Vec<f64>,
    pub scales: Vec<f64>,
}

fn combinations(
    n: usize,
    size: usize,
    mut visit: impl FnMut(&[usize]) -> Result<()>,
) -> Result<()> {
    let mut group: Vec<_> = (0..size).collect();
    loop {
        visit(&group)?;
        let Some(j) = (0..size).rev().find(|&j| group[j] < n - size + j) else {
            return Ok(());
        };
        group[j] += 1;
        for k in j + 1..size {
            group[k] = group[k - 1] + 1;
        }
    }
}

impl Scope {
    pub fn build(d: &TrainingData, kind: &str, order: usize, factors: &[String]) -> Result<Self> {
        let names = &d.variable_names;
        let p = names.len();
        let e = Encoding::fit(&d.features, names, factors, kind, 0)?;
        let mut scope = Self {
            encoding: e,
            groups: vec![],
            columns: vec![],
            centers: vec![],
            scales: vec![],
        };
        scope.check_size(d.n_samples())?;
        let powers = match kind {
            "quadratic" => 2,
            "polynomial" => 3,
            _ => 1,
        };
        let mut main = Vec::with_capacity(p);
        let mut start = 0;
        for (j, name) in names.iter().enumerate() {
            let levels = scope.encoding.levels.iter().find(|(i, _)| *i == j);
            let width = levels.map_or(1, |(_, levels)| levels.len() - 1);
            let columns = start..start + width;
            main.push(columns.clone());
            scope.groups.push(Group {
                name: name.clone(),
                atoms: vec![j],
                columns,
            });
            start += width;
            if levels.is_none() {
                for k in 2..=powers {
                    scope.groups.push(Group {
                        name: format!("I({name}^{k})"),
                        atoms: vec![p * (k - 1) + j],
                        columns: start..start + 1,
                    });
                    start += 1;
                }
            }
        }
        for degree in 2..=p.min(order + 1) {
            combinations(p, degree, |ids| scope.interaction(d, &main, ids))?;
        }
        scope.normalize(d)?;
        Ok(scope)
    }

    fn check_size(&self, n: usize) -> Result<()> {
        let p = self.encoding.terms.len();
        if p > MAX_COLUMNS || p.saturating_mul(n) > 2_000_000 {
            return Err("SDMFLOW_GLM_DESIGN_LIMIT: 公式展开上限为 96 列、200 万个数值".into());
        }
        Ok(())
    }

    fn interaction(
        &mut self,
        d: &TrainingData,
        main: &[std::ops::Range<usize>],
        ids: &[usize],
    ) -> Result<()> {
        let start = self.encoding.terms.len();
        let mut products: Vec<(Vec<Axis>, String)> = vec![(vec![], String::new())];
        for &id in ids {
            if start + products.len() * main[id].len() > MAX_COLUMNS {
                return Err("SDMFLOW_GLM_DESIGN_LIMIT: 交互项展开超过 96 列".into());
            }
            let mut expanded = Vec::new();
            for col in main[id].clone() {
                let name = &self.encoding.names[col];
                for (axes, label) in &products {
                    let mut next = axes.clone();
                    next.extend(self.encoding.terms[col].iter().cloned());
                    expanded.push((
                        next,
                        if label.is_empty() {
                            name.clone()
                        } else {
                            format!("{label}:{name}")
                        },
                    ));
                }
            }
            products = expanded;
        }
        for (term, name) in products {
            self.encoding.names.push(name);
            self.encoding.terms.push(term);
        }
        self.check_size(d.n_samples())?;
        let labels: Vec<_> = ids.iter().map(|&j| d.variable_names[j].as_str()).collect();
        self.groups.push(Group {
            name: labels.join(":"),
            atoms: ids.to_vec(),
            columns: start..self.encoding.terms.len(),
        });
        Ok(())
    }

    fn normalize(&mut self, d: &TrainingData) -> Result<()> {
        let n = d.n_samples() as f64;
        for term in &self.encoding.terms {
            let mut column: Vec<f64> = d
                .features
                .iter()
                .map(|x| term.iter().map(|a| a.value(x)).product())
                .collect();
            let center = column.iter().sum::<f64>() / n;
            let scale = (column.iter().map(|v| (v - center).powi(2)).sum::<f64>() / n).sqrt();
            if !center.is_finite() || !scale.is_finite() {
                return Err("SDMFLOW_GLM_FEATURE_OVERFLOW".into());
            }
            let scale = if scale > 0. { scale } else { 1. };
            for v in &mut column {
                *v = (*v - center) / scale;
            }
            self.columns.push(column);
            self.centers.push(center);
            self.scales.push(scale);
        }
        Ok(())
    }

    pub fn ids(&self, groups: &[usize]) -> Vec<usize> {
        groups
            .iter()
            .flat_map(|&i| self.groups[i].columns.clone())
            .collect()
    }

    pub fn labels(&self, groups: &[usize]) -> Vec<String> {
        groups
            .iter()
            .map(|&i| self.groups[i].name.clone())
            .collect()
    }

    pub fn subset(&self, cols: &[usize]) -> Encoding {
        Encoding {
            dimension: self.encoding.dimension,
            names: cols
                .iter()
                .map(|&i| self.encoding.names[i].clone())
                .collect(),
            levels: self.encoding.levels.clone(),
            terms: cols
                .iter()
                .map(|&i| self.encoding.terms[i].clone())
                .collect(),
        }
    }
}
