//! Spatial and tabular background selection under a fixed sampling stream.
use crate::sampling::Sampler;
use rstar::RTree;
use std::collections::{BTreeMap, BTreeSet};
type Result<T> = std::result::Result<T, String>;

fn unit(lon: f64, lat: f64) -> [f64; 3] {
    let (sl, cl) = lon.to_radians().sin_cos();
    let (sb, cb) = lat.to_radians().sin_cos();
    [cl * cb, sl * cb, sb]
}
fn valid(lon: f64, lat: f64) -> bool {
    (-180. ..=180.).contains(&lon) && (-90. ..=90.).contains(&lat)
}

pub struct NearestPresence(RTree<[f64; 3]>);
impl NearestPresence {
    pub fn new(points: &[(f64, f64)]) -> Result<Self> {
        if points.is_empty() || points.iter().any(|&(x, y)| !valid(x, y)) {
            return Err("SDMFLOW_PA_COORDINATES".into());
        }
        Ok(Self(RTree::bulk_load(
            points.iter().map(|&(x, y)| unit(x, y)).collect(),
        )))
    }
    pub fn km(&self, lon: f64, lat: f64) -> f64 {
        if !valid(lon, lat) {
            return f64::NAN;
        }
        let q = unit(lon, lat);
        let Some(p) = self.0.nearest_neighbor(q) else {
            return f64::NAN;
        };
        let squared = q.iter().zip(p).map(|(a, b)| (a - b).powi(2)).sum::<f64>();
        // terra's longitude/latitude distance grid uses the WGS84 equatorial radius.
        12756.274 * (0.5 * squared.sqrt()).clamp(0., 1.).asin()
    }
}

// The reference draws equal-size replicates together in order of first occurrence.
// Preserve the original repetition numbers when exporting selected rows.
pub fn plan(sizes: &[usize]) -> Vec<usize> {
    let mut visited = BTreeSet::new();
    let mut order = Vec::new();
    for &size in sizes {
        if visited.insert(size) {
            order.extend(
                sizes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &n)| (n == size).then_some(i)),
            );
        }
    }
    order
}

pub struct BackgroundRng(pub(crate) Sampler);
impl BackgroundRng {
    pub fn new(seed: u64) -> Result<Self> {
        if seed == 0 || seed > i32::MAX as u64 {
            return Err("SDMFLOW_PA_SEED".into());
        }
        Ok(Self(Sampler::new(seed)))
    }
    pub fn one(&mut self, n: usize) -> Result<usize> {
        if n == 0 || n > u32::MAX as usize {
            return Err("SDMFLOW_PA_POOL_SIZE".into());
        }
        if n == 1 {
            return Ok(0);
        }
        let bits = usize::BITS - (n - 1).leading_zeros();
        let mask = usize::MAX >> (usize::BITS - bits);
        loop {
            let mut value = 0;
            for _ in 0..=bits / 16 {
                value = (value << 16) | ((self.0.next_u32() >> 16) as usize);
            }
            if (value & mask) < n {
                return Ok(value & mask);
            }
        }
    }
    pub fn points(&mut self, mut population: Vec<u32>, count: usize) -> Result<Vec<u32>> {
        if count >= population.len() {
            return Ok(population);
        }
        (0..count)
            .map(|_| {
                let i = self.one(population.len())?;
                Ok(population.swap_remove(i))
            })
            .collect()
    }
    pub fn skip_raster(&mut self, n: usize, count: usize) {
        for _ in 0..n.min(count.saturating_mul(5)) {
            self.0.next_u32();
        }
    }
    /// The in-memory lon/lat branch of terra 1.8-93 uses cos(pi*y/360).
    /// This compatibility weighting is distinct from spherical cell area.
    pub fn terra_memory(
        &mut self,
        population: Vec<u32>,
        width: u32,
        north: f64,
        dy: f64,
        count: usize,
    ) -> Result<Vec<u32>> {
        self.latitude_sample(population, width, north, dy, count, true)
    }
    pub fn raster(
        &mut self,
        population: Vec<u32>,
        width: u32,
        north: f64,
        dy: f64,
        count: usize,
    ) -> Result<Vec<u32>> {
        self.latitude_sample(population, width, north, dy, count, false)
    }
    fn latitude_sample(
        &mut self,
        mut population: Vec<u32>,
        width: u32,
        north: f64,
        dy: f64,
        count: usize,
        terra: bool,
    ) -> Result<Vec<u32>> {
        if width == 0 || !north.is_finite() || !dy.is_finite() || dy <= 0. || north > 90. + 1e-6 {
            return Err("SDMFLOW_PA_BAD_GRID".into());
        }
        let Some(last) = population.iter().max() else {
            return Ok(Vec::new());
        };
        let rows = (*last / width) as usize + 1;
        if rows > 100000 || north - (rows as f64 - 0.5) * dy < -90. - 1e-6 {
            return Err("SDMFLOW_PA_BAD_GRID".into());
        }
        let factor = if terra { 0.5 } else { 1. };
        let latitude = (0..rows)
            .map(|r| {
                ((north - (r as f64 + 0.5) * dy).to_radians() * factor)
                    .cos()
                    .max(0.)
            })
            .collect::<Vec<_>>();
        let weight = |i: u32| latitude[(i / width) as usize];
        let n = population.len();
        if !terra && n <= count {
            self.skip_raster(n, count);
            return Ok(population);
        }
        let count = count.min(n);
        if count == 0 {
            return Ok(Vec::new());
        }
        heap_order(&mut population, weight);
        // Store prefix masses per block. Individual selections cost O(log n + block size).
        const B: usize = 64;
        let blocks = n.div_ceil(B);
        let mut sums = vec![0.; blocks + 1];
        let mut total = 0.;
        for (b, cells) in population.chunks(B).enumerate() {
            let value = cells.iter().map(|&i| weight(i)).sum::<f64>();
            total += value;
            adjust(&mut sums, b + 1, value);
        }
        let mut picked = Vec::with_capacity(count);
        let mut removed = vec![false; n];
        for _ in 0..count {
            if !total.is_finite() || total <= 0. {
                return Err("SDMFLOW_PA_ZERO_MASS".into());
            }
            let mut target = (self.0.next_u32() as f64 / 4294967296.) * total;
            let mut b = 0;
            let mut step = blocks.next_power_of_two();
            while step > 0 {
                let end = b + step;
                if end <= blocks && (sums[end] < target || sums[end] <= 0.) {
                    target -= sums[end];
                    b = end;
                }
                step >>= 1;
            }
            let mut chosen = None;
            for i in b * B..((b + 1) * B).min(n) {
                if removed[i] {
                    continue;
                }
                target -= weight(population[i]);
                if target <= 0. {
                    chosen = Some(i);
                    break;
                }
            }
            let i = chosen.ok_or("SDMFLOW_PA_WEIGHT_PRECISION")?;
            removed[i] = true;
            let w = weight(population[i]);
            total -= w;
            adjust(&mut sums, b + 1, -w);
            picked.push(population[i]);
        }
        // The extra draws consumed by the raster backend affect subsequent sets.
        for _ in count..n.min(count.saturating_mul(5)) {
            self.0.next_u32();
        }
        Ok(picked)
    }
}

fn adjust(a: &mut [f64], mut i: usize, value: f64) {
    while i < a.len() {
        a[i] += value;
        i += i & i.wrapping_neg();
    }
}

// A deterministic binary min-heap resolves ties among pixels on the same latitude.
fn heap_order(items: &mut [u32], weight: impl Fn(u32) -> f64) {
    let down = |data: &mut [u32], mut pos: usize| {
        let first = data[pos];
        let minimum = weight(first);
        while pos * 2 + 1 < data.len() {
            let mut child = pos * 2 + 1;
            if child + 1 < data.len() && weight(data[child + 1]) < weight(data[child]) {
                child += 1
            }
            if weight(data[child]) >= minimum {
                break;
            }
            data[pos] = data[child];
            pos = child;
        }
        data[pos] = first;
    };
    let n = items.len();
    for i in (0..n / 2).rev() {
        down(items, i)
    }
    for last in (1..n).rev() {
        items.swap(0, last);
        down(&mut items[..last], 0);
    }
}

pub fn level_sample(
    columns: &[Vec<i64>],
    covered: &[bool],
    priority: &[Vec<bool>],
    rng: &mut BackgroundRng,
) -> Result<Vec<usize>> {
    if columns
        .iter()
        .map(Vec::len)
        .chain(priority.iter().map(Vec::len))
        .any(|n| n != covered.len())
    {
        return Err("SDMFLOW_FACTOR_MASK_SIZE".into());
    }
    let mut seen = BTreeSet::new();
    let mut sampled = Vec::new();
    for column in columns {
        let mut remaining = column.iter().copied().collect::<BTreeSet<_>>();
        for (&code, &taken) in column.iter().zip(covered) {
            if taken {
                remaining.remove(&code);
            }
        }
        for step in 0..=priority.len() {
            if remaining.is_empty() {
                break;
            }
            let mut pool: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
            for (i, &code) in column.iter().enumerate() {
                if remaining.contains(&code) && priority.get(step).is_none_or(|mask| mask[i]) {
                    pool.entry(code).or_default().push(i);
                }
            }
            for (code, indices) in pool {
                let row = indices[rng.one(indices.len())?];
                remaining.remove(&code);
                if seen.insert(row) {
                    sampled.push(row);
                }
            }
        }
    }
    Ok(sampled)
}

#[test]
fn sparse_terra_sampling_uses_latitude_weighted_row_draws() {
    let weights = (0..360)
        .map(|i| (89.75 - i as f64 * 0.5).to_radians().cos())
        .collect::<Vec<_>>();
    let dist = Rows::new(&weights).unwrap();
    let mut rng = BackgroundRng::new(42).unwrap();
    let result = (0..20)
        .map(|_| dist.sample(&mut rng).unwrap() + 1)
        .collect::<Vec<_>>();
    assert_eq!(
        result,
        [
            234, 211, 74, 146, 234, 303, 327, 89, 110, 222, 283, 109, 139, 187, 153, 222, 158, 314,
            223, 146
        ]
    );
    let eligible = vec![
        42, 43, 147, 148, 158, 159, 266, 268, 275, 327, 633, 634, 663, 723, 751, 753, 759, 869,
        873, 901, 906, 959, 1021, 1023, 1036, 1084, 1088, 1112, 1121, 1159, 1195, 1216, 1221, 1228,
        1231, 1232, 1280, 1311,
    ];
    let mut rng = BackgroundRng::new(42).unwrap();
    let rows = (0..47)
        .map(|i| (82.000007823 - i as f64 * 3.).to_radians().cos())
        .collect::<Vec<_>>();
    let dist = Rows::new(&rows).unwrap();
    for (size, expected) in [
        (
            13,
            vec![
                268, 327, 663, 959, 1021, 1023, 1036, 1112, 1121, 1195, 1216, 1228, 1311,
            ],
        ),
        (
            16,
            vec![
                42, 43, 634, 753, 869, 873, 1036, 1084, 1088, 1121, 1195, 1221, 1232, 1280, 1311,
                159,
            ],
        ),
    ] {
        let mut v = dist
            .unique(&mut rng, 120, &eligible, size, || false)
            .unwrap();
        v.sort();
        let mut e = expected;
        e.sort();
        assert_eq!(v, e);
    }
}

enum Rows {
    Cumulative(Vec<u32>, Vec<f64>),
    Alias(Vec<usize>, Vec<f64>),
}
impl Rows {
    fn new(weights: &[f64]) -> Result<Self> {
        let sum = weights.iter().sum::<f64>();
        if sum <= 0. || !sum.is_finite() || weights.iter().any(|v| *v < 0.) {
            return Err("SDMFLOW_PA_ZERO_MASS".into());
        }
        let n = weights.len();
        let mut mass = weights
            .iter()
            .map(|x| x * n as f64 / sum)
            .collect::<Vec<_>>();
        if mass.iter().filter(|&&v| v > 0.1).count() <= 200 {
            let mut order = (0..n as u32).collect::<Vec<_>>();
            heap_order(&mut order, |i| weights[i as usize]);
            let mut total = 0.;
            let prefix = order
                .iter()
                .map(|&i| {
                    total += weights[i as usize] / sum;
                    total
                })
                .collect();
            Ok(Self::Cumulative(order, prefix))
        } else {
            let mut small = std::collections::VecDeque::new();
            let mut large = vec![];
            let mut alias = (0..n).collect::<Vec<_>>();
            for (index, &v) in mass.iter().enumerate() {
                if v < 1. {
                    small.push_back(index)
                } else {
                    large.push(index)
                }
            }
            while let (Some(i), Some(&j)) = (small.pop_front(), large.last()) {
                alias[i] = j;
                mass[j] -= 1. - mass[i];
                if mass[j] < 1. {
                    large.pop();
                    small.push_back(j);
                }
            }
            Ok(Self::Alias(alias, mass))
        }
    }
    fn sample(&self, rng: &mut BackgroundRng) -> Result<u32> {
        match self {
            Self::Cumulative(ids, cum) => {
                let u = rng.0.next_u32() as f64 / 4294967296.;
                Ok(ids[cum.partition_point(|&v| v < u).min(ids.len() - 1)])
            }
            Self::Alias(alias, mass) => {
                let i = rng.one(alias.len())?;
                let u = rng.0.next_u32() as f64 / 4294967296.;
                Ok(if u < mass[i] {
                    i as u32
                } else {
                    alias[i] as u32
                })
            }
        }
    }
    fn unique(
        &self,
        rng: &mut BackgroundRng,
        width: u32,
        eligible: &[u32],
        count: usize,
        cancel: impl Fn() -> bool,
    ) -> Result<Vec<u32>> {
        let mut picked = BTreeSet::new();
        let mut attempts = 0u64;
        while picked.len() < count {
            if cancel() {
                return Err("SDMFLOW_CANCELLED".into());
            }
            let size = (count - picked.len()) * 10;
            let rows = (0..size)
                .map(|_| self.sample(rng))
                .collect::<Result<Vec<_>>>()?;
            for row in rows {
                let id = row * width + rng.one(width as usize)? as u32;
                if picked.len() < count && eligible.binary_search(&id).is_ok() {
                    picked.insert(id);
                }
            }
            attempts += size as u64;
            if attempts > 100_000_000 && picked.len() < count {
                return Err(
                    "SDMFLOW_PA_TOO_SPARSE: 有效区域过于稀疏，建议先裁切输入范围或选用流式抽样"
                        .into(),
                );
            }
        }
        Ok(picked.into_iter().collect())
    }
}
impl BackgroundRng {
    pub fn sparse(
        &mut self,
        eligible: &[u32],
        width: u32,
        height: u32,
        north: f64,
        dy: f64,
        count: usize,
        cancel: impl Fn() -> bool,
    ) -> Result<Vec<u32>> {
        if width == 0
            || height == 0
            || height > 100000
            || width.checked_mul(height).is_none()
            || count > 100000
            || !north.is_finite()
            || !dy.is_finite()
            || dy <= 0.
            || eligible.last().is_some_and(|&id| id >= width * height)
            || eligible.windows(2).any(|p| p[0] >= p[1])
        {
            return Err("SDMFLOW_PA_BAD_GRID".into());
        }
        if eligible.len() <= count {
            return Ok(eligible.to_vec());
        }
        let weight = (0..height)
            .map(|i| (north - (i as f64 + 0.5) * dy).to_radians().cos().abs())
            .collect::<Vec<_>>();
        Rows::new(&weight)?.unique(self, width, eligible, count, cancel)
    }
}
