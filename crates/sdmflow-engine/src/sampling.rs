pub(crate) struct Sampler {
    mt: [u32; 624],
    pos: usize,
}
impl Sampler {
    pub(crate) fn new(seed: u64) -> Self {
        let mut x = (seed ^ (seed >> 32)) as u32;
        let mut step = || {
            x = x.wrapping_mul(69069).wrapping_add(1);
            x
        };
        for _ in 0..51 {
            step();
        }
        Self {
            mt: std::array::from_fn(|_| step()),
            pos: 624,
        }
    }
    pub(crate) fn tensor_cpu(seed: u64) -> Self {
        let mut mt = [0u32; 624];
        mt[0] = seed as u32;
        for i in 1..624 {
            let x = mt[i - 1];
            mt[i] = 1812433253u32
                .wrapping_mul(x ^ (x >> 30))
                .wrapping_add(i as u32);
        }
        Self { mt, pos: 624 }
    }
    pub(crate) fn uniform_fan_in(&mut self, n: usize) -> f64 {
        let limit = (1. / (n as f64).sqrt()) as f32;
        let p = (self.next_u32() & 0xffffff) as f32 / 16777216.;
        (2. * limit * p - limit) as f64
    }
    pub(crate) fn permutation(&mut self, indices: &mut [usize]) {
        let n = indices.len();
        for (i, v) in indices.iter_mut().enumerate() {
            *v = i;
        }
        for i in 0..n.saturating_sub(1) {
            let j = i + self.next_u32() as usize % (n - i);
            indices.swap(i, j);
        }
    }
    pub(crate) fn next_u32(&mut self) -> u32 {
        if self.pos == 624 {
            for i in 0..624 {
                let z = (self.mt[i] & 0x80000000) | (self.mt[(i + 1) % 624] & 0x7fffffff);
                self.mt[i] =
                    self.mt[(i + 397) % 624] ^ (z >> 1) ^ if z & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.pos = 0;
        }
        let mut v = self.mt[self.pos];
        self.pos += 1;
        v ^= v >> 11;
        v ^= (v << 7) & 0x9d2c5680;
        v ^= (v << 15) & 0xefc60000;
        v ^= v >> 18;
        v
    }
    pub(crate) fn folds(&mut self, n: usize, k: usize) -> Vec<usize> {
        self.draw((0..n).map(|i| i % k + 1).collect(), n)
    }
    pub(crate) fn draw(&mut self, mut population: Vec<usize>, count: usize) -> Vec<usize> {
        (0..count)
            .map(|_| {
                let len = population.len();
                let bits = usize::BITS - (len - 1).leading_zeros();
                let mask = usize::MAX.checked_shr(usize::BITS - bits).unwrap_or(0);
                loop {
                    let mut index = 0;
                    for _ in 0..=bits / 16 {
                        index = (index << 16) | ((self.next_u32() >> 16) as usize);
                    }
                    index &= mask;
                    if index < len {
                        break population.swap_remove(index);
                    }
                }
            })
            .collect()
    }
    fn partition(&mut self, indices: &[usize], k: usize, out: &mut [usize]) {
        let n = indices.len();
        let mut order = (0..n).map(|i| (self.next_u32(), i)).collect::<Vec<_>>();
        order.sort_unstable();
        let cuts = (1..k)
            .map(|j| (j as f64 * n as f64 / k as f64).round_ties_even() as usize)
            .collect::<Vec<_>>();
        for (&row, (_, index)) in indices.iter().zip(order) {
            out[row] = 1 + cuts.partition_point(|&end| end <= index);
        }
    }
}

// Match the public binary holdout and K-fold interfaces separately. The binary
// vector helper allocates a fixed total, while random CV rounds each class.
pub fn binary_folds(
    y: &[u8],
    method: &str,
    k: usize,
    fraction: f64,
    seed: u64,
    run: usize,
) -> Result<Vec<usize>, String> {
    binary_folds_after(y, method, k, fraction, seed, run, &[])
}

pub fn binary_folds_after(
    y: &[u8],
    method: &str,
    k: usize,
    fraction: f64,
    seed: u64,
    run: usize,
    prior: &[usize],
) -> Result<Vec<usize>, String> {
    if prior.len() > 100
        || prior.iter().any(|&n| n > 150000)
        || y.is_empty()
        || y.iter().any(|&v| v > 1)
        || seed > i32::MAX as u64
        || !(1..=50).contains(&run)
        || !(0. < fraction && fraction < 1.)
        || !(2..=30).contains(&k)
        || !matches!(method, "random" | "sample" | "kfold")
    {
        return Err("SDMFLOW_REFERENCE_SPLIT_OPTIONS".into());
    }
    let mut classes = [Vec::new(), Vec::new()];
    for (i, &v) in y.iter().enumerate() {
        classes[v as usize].push(i);
    }
    if classes
        .iter()
        .any(|c| c.len() < 2 || method == "kfold" && c.len() < k)
    {
        return Err("SDMFLOW_SPLIT_CLASS_SIZE".into());
    }
    let (seed, run) = if method == "sample" {
        let effective = seed + (run - 1) as u64;
        if effective > i32::MAX as u64 {
            return Err("SDMFLOW_REFERENCE_SPLIT_OPTIONS".into());
        }
        (effective, 1)
    } else {
        (seed, run)
    };
    let mut rng = Sampler::new(seed);
    let mut out = vec![1; y.len()];
    // A formatted PA object consumes a single random stream across successive
    // background sets and repetitions. Reproduce that prefix from saved sizes.
    for &neg in prior {
        let pos = classes[1].len();
        if method == "kfold" {
            for _ in 0..pos + neg {
                rng.next_u32();
            }
        } else if method == "random" {
            for n in [pos, neg] {
                let draws = (fraction * n as f64).round_ties_even() as usize;
                for len in (n - draws + 1..=n).rev() {
                    let bits = usize::BITS - (len - 1).leading_zeros();
                    let mask = usize::MAX.checked_shr(usize::BITS - bits).unwrap_or(0);
                    loop {
                        let mut value = 0;
                        for _ in 0..=bits / 16 {
                            value = (value << 16) | ((rng.next_u32() >> 16) as usize);
                        }
                        if (value & mask) < len {
                            break;
                        }
                    }
                }
            }
        }
    }
    if method == "kfold" {
        let first = y[0] as usize;
        for _ in 0..run {
            for category in [first, 1 - first] {
                rng.partition(&classes[category], k, &mut out);
            }
        }
    } else {
        let [neg, pos] = &classes;
        let (a, b) = if method == "sample" {
            let total = (fraction * y.len() as f64).ceil() as usize;
            let yes = (fraction * pos.len() as f64).ceil() as usize;
            (yes, total - yes)
        } else {
            (
                (fraction * pos.len() as f64).round_ties_even() as usize,
                (fraction * neg.len() as f64).round_ties_even() as usize,
            )
        };
        if a == 0 || b == 0 || a >= pos.len() || b >= neg.len() {
            return Err("SDMFLOW_SPLIT_EMPTY_CLASS".into());
        }
        for _ in 0..run {
            out.fill(1);
            for i in rng
                .draw(pos.clone(), a)
                .into_iter()
                .chain(rng.draw(neg.clone(), b))
            {
                out[i] = 0;
            }
        }
    }
    Ok(out)
}

// Reproduce the reference's five equal-width index bands evaluated in
// stable response order. This is not a rank transform of the observations.
pub fn response_folds(
    y: &[f64],
    kind: &str,
    levels: &[Vec<i64>],
    method: &str,
    k: usize,
    fraction: f64,
    seed: u64,
    run: usize,
) -> Result<Vec<usize>, String> {
    let factor = matches!(kind, "ordinal" | "multiclass");
    if !(factor || matches!(kind, "binary" | "abundance" | "count" | "relative"))
        || y.len() < 2
        || !(1..=50).contains(&run)
        || !(2..=30).contains(&k)
        || seed > i32::MAX as u64
        || !(fraction > 0. && fraction < 1.)
        || y.iter().any(|&v| {
            !v.is_finite()
                || v < 0.
                || (factor && (v.fract() != 0. || v >= 64.))
                || kind == "relative" && v > 1.
                || kind == "binary" && v != 0. && v != 1.
                || kind == "count" && v.fract() != 0.
        })
    {
        return Err("SDMFLOW_REFERENCE_SPLIT_OPTIONS".into());
    }
    let mut stream = crate::background::BackgroundRng(Sampler::new(seed));
    let mut out = vec![1; y.len()];
    match method {
        "kfold" => {
            if y.len() < k {
                return Err("SDMFLOW_SPLIT_CLASS_SIZE".into());
            }
            let mut order = (0..y.len()).collect::<Vec<_>>();
            let scale = if kind == "relative" { 100. } else { 1. };
            order.sort_by_key(|&i| (y[i] * scale) as u64);
            let mut bands: [Vec<usize>; 5] = std::array::from_fn(|_| Vec::new());
            let mut seen = Vec::new();
            for (row, index) in order.into_iter().enumerate() {
                let band = (5 * index).saturating_sub(1) / (y.len() - 1);
                if bands[band].is_empty() {
                    seen.push(band);
                }
                bands[band].push(row);
            }
            for _ in 0..run {
                for &band in &seen {
                    let indices = &bands[band];
                    if indices.len() == 1 {
                        out[indices[0]] = 1;
                    } else {
                        stream.0.partition(indices, k.min(indices.len()), &mut out);
                    }
                }
            }
        }
        "random" => {
            let mut groups = vec![Vec::new(); if factor { 64 } else { 2 }];
            for (i, &value) in y.iter().enumerate() {
                let key = if factor {
                    value as usize
                } else {
                    usize::from(value == 0.)
                };
                groups[key].push(i);
            }
            let covered = vec![false; y.len()];
            for _ in 0..run {
                out.fill(1);
                let reserved = crate::background::level_sample(levels, &covered, &[], &mut stream)?;
                for &i in &reserved {
                    out[i] = 0;
                }
                // The reference deducts the total reserved count from each group.

                for ids in &groups {
                    let take = (fraction * ids.len() as f64).round_ties_even() as usize;
                    let take = take.saturating_sub(reserved.len());
                    if take == 0 {
                        continue;
                    }
                    let pool = ids
                        .iter()
                        .copied()
                        .filter(|&i| out[i] != 0)
                        .collect::<Vec<_>>();
                    for i in stream.0.draw(pool, take) {
                        out[i] = 0;
                    }
                }
            }
        }
        _ => return Err("SDMFLOW_REFERENCE_SPLIT_OPTIONS".into()),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_nonbinary_splits_include_small_bands_and_factor_predictors() {
        let y = [4., 0., 3., 2., 3., 1., 0., 1., 2., 1., 4., 2., 0., 3., 1.];
        let split = |kind, method, levels: &[Vec<i64>]| {
            response_folds(&y, kind, levels, method, 5, 0.75, 42, 2).unwrap()
        };
        assert_eq!(
            split("count", "kfold", &[]),
            [3, 1, 1, 1, 2, 2, 3, 3, 3, 3, 1, 2, 2, 2, 1]
        );
        assert_eq!(
            split("abundance", "random", &[]),
            [1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 1]
        );
        assert_eq!(
            split("ordinal", "random", &[]),
            [0, 1, 0, 1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0]
        );
        let cat = (0..15).map(|i| i % 3).collect();
        assert_eq!(
            split("count", "random", &[cat]),
            [0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 1, 1, 1, 1, 0]
        );
        assert!(response_folds(&y, "ordinal", &[vec![1]], "random", 5, 0.75, 42, 2).is_err());
        assert!(response_folds(&y, "ordinal", &[], "sample", 5, 0.75, 42, 2).is_err());
    }

    #[test]
    fn internal_folds_match_r_sample_without_replacement() {
        assert_eq!(
            Sampler::new(42).folds(20, 10),
            [7, 5, 1, 10, 4, 2, 10, 8, 8, 7, 6, 9, 9, 6, 4, 5, 2, 3, 3, 1]
        );
        assert_eq!(
            Sampler::new(314).folds(12, 3),
            [3, 3, 1, 2, 1, 2, 3, 1, 2, 1, 2, 3]
        );
        assert_eq!(
            Sampler::new(42).folds(2006, 10)[..16],
            [1, 1, 7, 8, 2, 10, 4, 9, 2, 7, 4, 3, 6, 5, 5, 2]
        );
    }
}
