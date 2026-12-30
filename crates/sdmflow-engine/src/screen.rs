//! Deterministic, training-only collinearity filter. No labels are used.
use crate::{
    model_trait::TrainingData,
    predictors::{vifs, FoldPredictors, Status},
};
use nalgebra::DMatrix;
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, String>;

mod ranks;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    #[default]
    Pearson,
    Spearman,
}
fn is_default(v: &Method) -> bool {
    *v == Method::Pearson
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Screen {
    #[serde(default, skip_serializing_if = "is_default")]
    pub method: Method,
    pub max_correlation: Option<f64>,
    pub max_vif: Option<f64>,
    #[serde(default)]
    pub protect: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Removal {
    pub variable: String,
    pub reason: String,
    pub against: Option<String>,
    pub value: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Selection {
    pub n_train: usize,
    pub original: Vec<String>,
    pub indices: Vec<usize>,
    pub retained: Vec<String>,
    pub removed: Vec<Removal>,
}
impl Selection {
    fn valid_mapping(&self) -> bool {
        !self.indices.is_empty()
            && self.indices.len() == self.retained.len()
            && self
                .indices
                .last()
                .is_some_and(|&j| j < self.original.len())
            && self.indices.windows(2).all(|p| p[0] < p[1])
    }
    pub fn project<'a>(&self, x: &[f64], buf: &'a mut [f64; 24]) -> Option<&'a [f64]> {
        if x.len() != self.original.len() || !self.valid_mapping() || self.indices.len() > buf.len()
        {
            return None;
        }
        for (&index, out) in self.indices.iter().zip(buf.iter_mut()) {
            *out = *x.get(index)?;
        }
        Some(&buf[..self.indices.len()])
    }
    pub fn validate_for(&self, names: &[String]) -> Result<()> {
        if names != self.original {
            return Err("SDMFLOW_SCREEN_NAMES".into());
        }
        if !self.valid_mapping()
            || self
                .indices
                .iter()
                .zip(&self.retained)
                .any(|(&j, name)| self.original[j] != *name)
        {
            return Err("SDMFLOW_SCREEN_INDEX".into());
        }
        Ok(())
    }
    pub fn reduce(&self, data: &mut TrainingData) -> Result<()> {
        self.validate_for(&data.variable_names)?;
        if data.features.iter().any(|r| r.len() != self.original.len()) {
            return Err("SDMFLOW_SCREEN_INDEX".into());
        }
        for row in &mut data.features {
            // Indices are kept in increasing order; compact the row in place.
            for (pos, &index) in self.indices.iter().enumerate() {
                row[pos] = row[index];
            }
            row.truncate(self.indices.len());
        }
        data.variable_names = self.retained.clone();
        Ok(())
    }
}
impl Screen {
    pub fn validate(&self, names: &[String]) -> Result<()> {
        if (self.max_correlation.is_none() && self.max_vif.is_none())
            || self.max_correlation.is_some_and(|x| !(x > 0. && x <= 1.))
            || self.max_vif.is_some_and(|v| !v.is_finite() || v < 1.)
        {
            return Err(
                "SDMFLOW_SCREEN_THRESHOLD: 至少指定一项，相关阈值为 (0,1]，VIF 阈值至少为 1".into(),
            );
        }
        let mut seen = std::collections::HashSet::new();
        if let Some(name) = self.protect.iter().find(|name| !seen.insert(name.as_str())) {
            return Err(format!("SDMFLOW_SCREEN_DUPLICATE: 重复的保护变量 {name}"));
        }
        if let Some(bad) = self.protect.iter().find(|x| !names.contains(x)) {
            return Err(format!(
                "SDMFLOW_SCREEN_UNKNOWN: 未找到要求保留的变量 {bad}"
            ));
        }
        Ok(())
    }
    pub fn select<'a>(
        &self,
        names: &[String],
        factors: &[String],
        rows: impl Iterator<Item = &'a [f64]>,
    ) -> Result<Selection> {
        self.validate(names)?;
        let cat: Vec<_> = names.iter().map(|x| factors.contains(x)).collect();
        let mut moments = FoldPredictors::new(&cat, 1)?;
        let mut ranks = (self.method == Method::Spearman && self.max_correlation.is_some())
            .then(|| ranks::Ranks::new(names.len()));
        for row in rows {
            moments.observe(0, row)?;
            if let Some(ledger) = ranks.as_mut() {
                ledger.observe(row, &cat)?;
            }
        }
        let diag = moments.training(1)?;
        if diag.n_train < 3 {
            return Err("SDMFLOW_SCREEN_DATA: 每个训练子集至少需要三条记录".into());
        }
        let mut corr = DMatrix::<f64>::identity(names.len(), names.len());
        for pair in &diag.pairs {
            if let Some(r) = pair.pearson {
                // Match the diagnostic's machine-precision test even at the inclusive limit 1.
                let r = if pair.status == Status::Collinear {
                    r.signum()
                } else {
                    r
                };
                corr[(pair.x, pair.y)] = r;
                corr[(pair.y, pair.x)] = r;
            }
        }
        let protected: Vec<_> = names.iter().map(|v| self.protect.contains(v)).collect();
        let mut active = Vec::new();
        let mut removed = Vec::new();
        for (i, v) in diag.variables.iter().enumerate() {
            match v.status {
                Status::Categorical => (),
                Status::Constant if protected[i] => {
                    return Err(format!(
                        "SDMFLOW_SCREEN_PROTECTED: {} 在训练集中是常量",
                        names[i]
                    ))
                }
                Status::Constant => removed.push(Removal {
                    variable: names[i].clone(),
                    reason: "constant".into(),
                    against: None,
                    value: None,
                }),
                Status::NumericalIssue => {
                    return Err(format!("SDMFLOW_SCREEN_NUMERIC: {}", names[i]))
                }
                _ => active.push(i),
            }
        }
        if diag
            .pairs
            .iter()
            .any(|v| v.status == Status::NumericalIssue)
        {
            return Err("SDMFLOW_SCREEN_NUMERIC".into());
        }
        let spearman = ranks.map(ranks::Ranks::correlations);
        let pairwise = spearman.as_ref().unwrap_or(&corr);
        while active.len() > 1 {
            let Some((index, why, peer, val)) =
                self.worst(&active, pairwise, &corr, &protected, names)?
            else {
                break;
            };
            removed.push(Removal {
                variable: names[index].clone(),
                reason: why.into(),
                against: peer.map(|j| names[j].clone()),
                value: val,
            });
            active.retain(|&j| j != index);
        }
        let indices: Vec<_> = (0..names.len())
            .filter(|i| cat[*i] || active.contains(i))
            .collect();
        if indices.is_empty() {
            return Err("SDMFLOW_SCREEN_EMPTY: 所有连续变量均为常量".into());
        }
        let retained = indices.iter().map(|&i| names[i].clone()).collect();
        Ok(Selection {
            n_train: diag.n_train,
            original: names.to_owned(),
            indices,
            retained,
            removed,
        })
    }
    fn worst(
        &self,
        active: &[usize],
        corr: &DMatrix<f64>,
        raw_pearson: &DMatrix<f64>,
        protected: &[bool],
        names: &[String],
    ) -> Result<Option<Step>> {
        // Remove the more redundant predictor from the strongest conflicting pair.
        if let Some(limit) = self.max_correlation {
            let strongest = active
                .iter()
                .enumerate()
                .flat_map(|(i, &a)| active[..i].iter().map(move |&b| (a, b, corr[(a, b)].abs())))
                .filter(|&(_, _, v)| v >= limit)
                .max_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((a, b, value)) = strongest {
                if protected[a] && protected[b] {
                    return Err(format!(
                        "SDMFLOW_SCREEN_PROTECTED: {} 与 {} 相关性超限",
                        names[a], names[b]
                    ));
                }
                let redundancy = |i: usize| active.iter().map(|&j| corr[(i, j)].abs()).sum::<f64>();
                let drop_a =
                    protected[b] || (!protected[a] && redundancy(a) >= redundancy(b) - 1e-12);
                let (target, other) = if drop_a { (a, b) } else { (b, a) };
                let kind = if self.method == Method::Spearman {
                    "spearman"
                } else {
                    "correlation"
                };
                return Ok(Some((target, kind, Some(other), Some(value))));
            }
        }
        let Some(limit) = self.max_vif else {
            return Ok(None);
        };
        let ratios = vifs(raw_pearson.select_rows(active).select_columns(active))
            .ok_or("SDMFLOW_SCREEN_NUMERIC")?;
        if ratios.iter().all(|v| v.is_some_and(|x| x <= limit + 1e-10)) {
            return Ok(None);
        }
        let largest = active
            .iter()
            .copied()
            .zip(ratios.iter().copied())
            .filter(|(i, _)| !protected[*i])
            .max_by(|a, b| {
                a.1.unwrap_or(f64::INFINITY)
                    .total_cmp(&b.1.unwrap_or(f64::INFINITY))
            });
        let Some((j, value)) = largest else {
            return Err("SDMFLOW_SCREEN_PROTECTED: 保留变量之间 VIF 仍超过阈值".into());
        };
        Ok(Some((
            j,
            if value.is_none() { "singular" } else { "vif" },
            None,
            value,
        )))
    }
}
type Step = (usize, &'static str, Option<usize>, Option<f64>);
