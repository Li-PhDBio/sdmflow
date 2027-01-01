//! Row-preserving ENMeval partitions. Group zero never designates a held-out row.
mod bioclim;
mod block;
mod chess;
pub(crate) mod profile;
pub use crate::entropy::MaximumEntropy;
pub use profile::EnmInput;

use crate::sampling::Sampler;
pub use bioclim::Bioclim;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub presence: bool,
    pub lon: f64,
    pub lat: f64,
    /// Zero-based (row, column) of a valid source cell, from the northwest.
    pub cell: Option<(usize, usize)>,
    pub group: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Partition {
    pub groups: Vec<usize>,
    /// Iterate only these groups. The full fit uses all rows independently.
    pub folds: Vec<usize>,
}

type Result<T> = std::result::Result<T, String>;

/// Groups are mapped to original indices, even for interleaved presences and background.
/// External test occurrences must be kept outside this slice.
pub fn partition(
    method: &str,
    points: &[Point],
    orientation: &str,
    aggregation: &[usize],
    kfolds: usize,
    seed: u64,
) -> Result<Partition> {
    let occ: Vec<_> = points
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.presence.then_some(i))
        .collect();
    if occ.is_empty() {
        return Err("SDMFLOW_ENM_PRESENCES: 缺少有效存在记录".into());
    }
    let mut groups = vec![0; points.len()];
    match method {
        "none" | "testing" => {
            return Ok(Partition {
                groups,
                folds: vec![],
            })
        }
        "jackknife" => {
            for (i, &row) in occ.iter().enumerate() {
                groups[row] = i + 1;
            }
        }
        "randomkfold" => random(&occ, &mut groups, kfolds, seed)?,
        "block" => block::assign(points, occ, orientation, &mut groups)?,
        "checkerboard" | "checkerboard1" | "checkerboard2" => {
            chess::assign(method, points, aggregation, &mut groups)?
        }
        "user" => {
            for (i, p) in points.iter().enumerate() {
                groups[i] = p.group.ok_or_else(|| {
                    format!(
                        "SDMFLOW_ENM_GROUP: 第 {} 条记录缺少组号，复用背景请填写 0",
                        i + 1
                    )
                })?;
            }
        }
        _ => return Err(format!("SDMFLOW_ENM_PARTITION: 未知分区方式 {method}")),
    }
    let folds = validate(points, &groups)?;
    Ok(Partition { groups, folds })
}

fn validate(points: &[Point], groups: &[usize]) -> Result<Vec<usize>> {
    let k = groups.iter().copied().max().unwrap_or(0);
    if k < 2 || k > points.len() {
        return Err("SDMFLOW_ENM_GROUPS: 至少需要两个非空验证组，存在点组号须从 1 起连续".into());
    }
    let mut used = vec![false; k];
    for (p, &g) in points.iter().zip(groups) {
        if p.presence {
            if g == 0 {
                return Err("SDMFLOW_ENM_GROUP: 存在点的验证组号不得为 0".into());
            }
            used[g - 1] = true;
        }
    }
    if let Some(g) = used.iter().position(|&v| !v) {
        return Err(format!(
            "SDMFLOW_ENM_GROUPS: 第 {} 组缺少存在点，请检查分组或聚合尺度",
            g + 1
        ));
    }
    Ok((1..=k).collect())
}

// predicts::folds uses order(runif(n)) on the original sequence of rounded
// group sizes, not sample() and not inverse ranks. Tie breaks are input order.
fn random(occ: &[usize], groups: &mut [usize], k: usize, seed: u64) -> Result<()> {
    if !(2..=occ.len()).contains(&k) {
        return Err("SDMFLOW_ENM_KFOLDS: 折数须介于 2 和存在点数之间".into());
    }
    if seed > i32::MAX as u64 {
        return Err("SDMFLOW_ENM_SEED: 随机分折种子须在 0 至 2147483647 之间".into());
    }
    assign_random(occ, groups, k, &mut Sampler::new(seed))
}
fn assign_random(
    occ: &[usize],
    groups: &mut [usize],
    k: usize,
    stream: &mut Sampler,
) -> Result<()> {
    if !(2..=occ.len()).contains(&k) {
        return Err("SDMFLOW_ENM_KFOLDS".into());
    }
    let mut order: Vec<_> = (0..occ.len()).map(|i| (stream.next_u32(), i)).collect();
    order.sort_unstable();
    let width = occ.len() as f64 / k as f64;
    let cuts: Vec<_> = (1..k)
        .map(|j| (width * j as f64).round_ties_even() as usize)
        .collect();
    for (&row, (_, i)) in occ.iter().zip(order) {
        groups[row] = cuts.partition_point(|&cut| cut <= i) + 1;
    }
    Ok(())
}

/// One persistent base-R-compatible random stream per null experiment.
pub struct NullSampler(Sampler);
impl NullSampler {
    pub fn new(seed: u64) -> Self {
        Self(Sampler::new(seed))
    }
    pub fn select(&mut self, pool: &[usize], n: usize) -> Result<Vec<usize>> {
        if n > pool.len() {
            return Err("SDMFLOW_ENM_NULL_POOL: 可用样本少于分组所需数量".into());
        }
        Ok(self.0.draw(pool.to_vec(), n))
    }
    pub fn random_groups(&mut self, n: usize, k: usize) -> Result<Vec<usize>> {
        let mut groups = vec![0; n];
        assign_random(&(0..n).collect::<Vec<_>>(), &mut groups, k, &mut self.0)?;
        Ok(groups)
    }
}

/// Keep the R stream position after random background sampling.
pub fn after_background(
    rng: &mut crate::background::BackgroundRng,
    n: usize,
    k: usize,
) -> Result<Vec<usize>> {
    if n > 150_000 {
        return Err("SDMFLOW_ENM_PRESENCES".into());
    }
    let mut groups = vec![0; n];
    assign_random(&(0..n).collect::<Vec<_>>(), &mut groups, k, &mut rng.0)?;
    Ok(groups)
}
