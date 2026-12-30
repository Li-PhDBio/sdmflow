//! Uniform ordered pairs with replacement, never a self-pair. Both orientations
//! of an unordered pair have the same distance. No pairwise matrix is stored.
use super::{squared, Point};
use crate::sampling::Sampler;
use serde::Serialize;

pub const MIN_PAIR_SAMPLE: usize = 10_000;
pub const MAX_PAIR_SAMPLE: usize = 2_000_000;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Normalization {
    pub method: &'static str,
    pub total_pairs: u64,
    pub sample_size: u64,
    pub seed: Option<u64>,
    pub standard_error: f64,
}

impl Normalization {
    pub(super) fn exact(n: usize) -> Self {
        let total = n as u64 * (n as u64 - 1) / 2;
        Self {
            method: "all_pairs",
            total_pairs: total,
            sample_size: total,
            seed: None,
            standard_error: 0.,
        }
    }
}

// Rejection avoids the bias of reducing a 32-bit draw modulo a non-power of two.
fn draw(rng: &mut Sampler, n: usize) -> usize {
    let len = n as u32;
    let reject = len.wrapping_neg() % len;
    loop {
        let value = rng.next_u32();
        if value >= reject {
            return (value % len) as usize;
        }
    }
}

pub(super) fn sample(
    points: &[Point],
    budget: usize,
    seed: u64,
    cancelled: &impl Fn() -> bool,
) -> Result<(f64, Normalization), String> {
    let mut rng = Sampler::new(seed);
    let mut mean = 0.;
    let mut m2 = 0.;
    let n = points.len();
    for k in 1..=budget {
        if k % 1024 == 1 && cancelled() {
            return Err(super::CANCELLED.into());
        }
        let a = draw(&mut rng, n);
        let b = draw(&mut rng, n - 1);
        let b = b + usize::from(b >= a);
        let d = squared(&points[a].x, &points[b].x).sqrt();
        let delta = d - mean;
        mean += delta / k as f64;
        m2 += delta * (d - mean);
    }
    let se = (m2 / ((budget - 1) as f64 * budget as f64)).sqrt();
    if !mean.is_finite() || mean <= 0. || !se.is_finite() {
        return Err(
            "SDMFLOW_AOA_DISTANCE: 点对样本的均距或标准误无效，请检查变量并增大抽样量".into(),
        );
    }
    Ok((
        mean,
        Normalization {
            method: "sampled_pairs_with_replacement",
            total_pairs: n as u64 * (n as u64 - 1) / 2,
            sample_size: budget as u64,
            seed: Some(seed),
            standard_error: se,
        },
    ))
}
