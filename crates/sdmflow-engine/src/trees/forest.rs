//! Numeric-feature classification and regression forests. Bootstrap counts, membership,
//! and terminal class votes have distinct roles throughout fitting.
use super::{TrainingData, TreeOptions};
use crate::sampling::Sampler;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Step {
    Vote(usize),
    Mean(f64),
    Branch {
        column: usize,
        boundary: f64,
        left: usize,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Ballot(Vec<Step>);
impl Ballot {
    fn vote(&self, x: &[f64]) -> Option<usize> {
        match self.leaf(x)? {
            Step::Vote(c) => Some(*c),
            _ => None,
        }
    }
    fn leaf(&self, x: &[f64]) -> Option<&Step> {
        let mut i = 0;
        loop {
            match *self.0.get(i)? {
                Step::Vote(_) | Step::Mean(_) => return self.0.get(i),
                Step::Branch {
                    column,
                    boundary,
                    left,
                } => {
                    if left <= i || !boundary.is_finite() {
                        return None;
                    }
                    i = left.checked_add(usize::from(*x.get(column)? > boundary))?;
                }
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VoteForest {
    features: usize,
    classes: usize,
    binary: bool,
    trees: Vec<Ballot>,
}

fn unit(rng: &mut Sampler) -> f64 {
    f64::from(rng.next_u32()).max(0.5) / 4294967296.
}

// A record high also consumes a draw in the reference random stream.
fn choose_max<T: Copy + Default + PartialOrd>(freq: &[T], rng: &mut Sampler) -> usize {
    let (mut winner, mut best, mut count) = (0, T::default(), 1);
    for (label, &n) in freq.iter().enumerate() {
        if n < best {
            continue;
        }
        let u = unit(rng);
        if n > best {
            winner = label;
            best = n;
            count = 2;
        } else {
            count += 1;
            if u < 1. / count as f64 {
                winner = label;
            }
        }
    }
    winner
}

struct Pool {
    cdf: Vec<(f64, usize)>,
    draws: usize,
}

impl Pool {
    fn new(d: &TrainingData, group: Option<usize>, size: usize) -> Result<Self, String> {
        let mut sum = 0.;
        let mut cdf = Vec::new();
        for (i, &label) in d.labels.iter().enumerate() {
            if group.is_none_or(|g| g == label as usize) {
                sum += d.weights.as_ref().map_or(1., |w| w[i]);
                cdf.push((sum, i));
            }
        }
        if cdf.is_empty() || !sum.is_finite() || sum <= 0. {
            return Err("SDMFLOW_RF_SAMPLING".into());
        }
        for p in &mut cdf {
            p.0 /= sum;
        }
        Ok(Self { cdf, draws: size })
    }

    fn draw(&self, rng: &mut Sampler) -> usize {
        let x = unit(rng);
        self.cdf[self.cdf.partition_point(|v| v.0 <= x)].1
    }
    fn sample(&self, rng: &mut Sampler, bag: &mut [usize]) {
        for _ in 0..self.draws {
            bag[self.draw(rng)] += 1;
        }
    }
}

// Equal-valued ranks can affect floating-point impurity updates. Use the
// Singleton ordering convention for the index permutation, never change X.
fn feature_ranks(data: &TrainingData, col: usize) -> Vec<usize> {
    let mut order = (0..data.n_samples()).collect::<Vec<_>>();
    order_column(&mut order, |i| data.features[i][col]);
    let mut ranks = vec![0; order.len()];
    for (rank, id) in order.into_iter().enumerate() {
        ranks[id] = rank;
    }
    ranks
}

fn order_column(order: &mut [usize], value: impl Fn(usize) -> f64) {
    let total = order.len();
    let mut work = vec![(0, order.len())];
    let mut fraction = 48usize;
    while let Some((start, end)) = work.pop() {
        let n = end - start;
        if n < 2 {
            continue;
        }
        let part = &mut order[start..end];
        if n <= 11 && start > 0 {
            part.sort_by(|&i, &j| value(i).total_cmp(&value(j)));
            continue;
        }
        if n <= 11 || n == total {
            fraction = if fraction < 76 {
                fraction + 5
            } else {
                fraction - 28
            };
        }
        let pivot = (n - 1) * fraction / 128;
        for (a, b) in [(0, pivot), (pivot, n - 1), (0, pivot)] {
            if value(part[a]) > value(part[b]) {
                part.swap(a, b);
            }
        }
        let key = value(part[pivot]);
        let (mut lo, mut hi) = (1, n - 2);
        loop {
            while value(part[lo]) < key {
                lo += 1;
            }
            while value(part[hi]) > key {
                hi -= 1;
            }
            if lo > hi {
                break;
            }
            part.swap(lo, hi);
            lo += 1;
            hi -= 1;
        }
        let a = (start, start + hi + 1);
        let b = (start + lo, end);
        if hi + 1 <= n - lo {
            work.extend([b, a]);
        } else {
            work.extend([a, b]);
        }
    }
}

struct Trainer<'a> {
    data: &'a TrainingData,
    classes: usize,
    prior: Vec<f64>,
    ranks: Vec<Vec<usize>>,
    opt: &'a TreeOptions,
    mtry: usize,
}

impl Trainer<'_> {
    fn partition(
        &self,
        ids: &mut [usize],
        bag: &[f64],
        counts: &[f64],
        rng: &mut Sampler,
    ) -> Option<(usize, f64)> {
        let mut choices = (0..self.data.n_features()).collect::<Vec<_>>();
        let mut best = None;
        let mut score = f64::NEG_INFINITY;
        let total: f64 = counts.iter().sum();
        let squared = counts.iter().map(|&n| n * n).sum::<f64>();
        for _ in 0..self.mtry {
            let col = choices.swap_remove((unit(rng) * choices.len() as f64) as usize);
            let value = |i: usize| self.data.features[i][col];
            ids.sort_unstable_by_key(|&i| self.ranks[col][i]);
            let mut freq = vec![0.; self.classes];
            let mut right = counts.to_vec();
            let (mut left, mut rest, mut l2, mut r2) = (0., total, 0., squared);
            let mut ties = 1;
            for pair in ids.windows(2) {
                let index = pair[0];
                let class = self.data.labels[index] as usize;
                let w = bag[index];
                // Incremental sums preserve class-prior rounding at tied cuts.
                l2 += w * (2. * freq[class] + w);
                r2 += w * (w - 2. * right[class]);
                right[class] -= w;
                rest -= w;
                left += w;
                freq[class] += w;
                let lo = value(index);
                let hi = value(pair[1]);
                if lo == hi {
                    continue;
                }
                let target = l2 / left + r2 / rest;
                if target < score {
                    continue;
                }
                let u = unit(rng);
                let accept = if target > score {
                    score = target;
                    ties = 2;
                    true
                } else {
                    ties += 1;
                    u < 1. / ties as f64
                };
                if accept {
                    let mid = lo * 0.5 + hi * 0.5;
                    best = Some((col, if mid >= hi { lo } else { mid }));
                }
            }
        }
        best
    }

    fn grow(&self, bag: &[usize], rng: &mut Sampler) -> Option<Ballot> {
        let root: Vec<_> = (0..bag.len()).filter(|&i| bag[i] > 0).collect();
        let mut weights = vec![0.; bag.len()];
        let mut root_counts = vec![0.; self.classes];
        // randomForest 在根节点按每次抽取累加类别权重，子节点才按样本合计。
        // 先合并重复抽取会改变浮点舍入，进而改变同分判定与后续随机序列。
        for &i in &root {
            let class = self.data.labels[i] as usize;
            for _ in 0..bag[i] {
                weights[i] += self.prior[class];
                root_counts[class] += self.prior[class];
            }
        }
        let mut queue = VecDeque::from([(root, 0usize)]);
        let mut nodes = Vec::new();
        let mut leaves = Vec::new();
        while let Some((mut ids, depth)) = queue.pop_front() {
            let counts = if depth == 0 {
                std::mem::take(&mut root_counts)
            } else {
                let mut counts = vec![0.; self.classes];
                for &i in &ids {
                    counts[self.data.labels[i] as usize] += weights[i];
                }
                counts
            };
            let pure = counts.iter().filter(|&&v| v > 0.).count() < 2;
            if depth == 0 && pure {
                return None;
            }
            let can_split = !pure
                && (depth == 0 || ids.len() > self.opt.min_leaf)
                && self.opt.rf_depth_limit.is_none_or(|limit| depth < limit);
            if let Some((col, boundary)) = can_split
                .then(|| self.partition(&mut ids, &weights, &counts, rng))
                .flatten()
            {
                let left = nodes.len() + 1 + queue.len();
                nodes.push(Step::Branch {
                    column: col,
                    boundary,
                    left,
                });
                ids.sort_unstable_by_key(|&i| self.ranks[col][i]);
                let (lower, upper) = ids
                    .into_iter()
                    .partition(|&i| self.data.features[i][col] <= boundary);
                queue.push_back((lower, depth + 1));
                queue.push_back((upper, depth + 1));
            } else {
                leaves.push((nodes.len(), counts));
                nodes.push(Step::Vote(0));
            }
        }
        for (index, counts) in leaves {
            nodes[index] = Step::Vote(choose_max(&counts, rng));
        }
        (nodes.len() > 1).then_some(Ballot(nodes))
    }
}

impl VoteForest {
    pub(crate) fn train(
        data: &TrainingData,
        classes: usize,
        binary: bool,
        down: bool,
        opt: &TreeOptions,
        seed: u64,
    ) -> Result<Self, String> {
        let features = data.n_features();
        opt.validate(features)?;
        let n = data.n_samples();
        if !(2..=64).contains(&classes)
            || seed > i32::MAX as u64
            || n.saturating_mul(classes) > 8_000_000
            || n.saturating_mul(features) > 32_000_000
        {
            return Err("SDMFLOW_RF_OPTIONS".into());
        }
        let pools = if down {
            let ones = data.labels.iter().filter(|&&v| v == 1.).count();
            let size = ones.min(n - ones);
            vec![
                Pool::new(data, Some(0), size)?,
                Pool::new(data, Some(1), size)?,
            ]
        } else {
            vec![Pool::new(data, None, n)?]
        };
        let mut prior = vec![0.; classes];
        for &label in &data.labels {
            prior[label as usize] += 1.;
        }
        for freq in &mut prior {
            if *freq == 0. {
                return Err("SDMFLOW_RF_MISSING_CLASS".into());
            }
            *freq = (*freq / n as f64) * n as f64 / *freq;
        }
        let ranks = (0..features).map(|col| feature_ranks(data, col)).collect();
        let trainer = Trainer {
            data,
            classes,
            prior,
            ranks,
            opt,
            mtry: opt
                .mtry
                .unwrap_or_else(|| (features as f64).sqrt() as usize),
        };
        let mut stream = Sampler::new(seed);
        let mut oob = vec![0usize; classes * n];
        let mut trees = Vec::with_capacity(opt.trees);
        let mut bag = vec![0; n];
        let mut node_count = 0;
        for _ in 0..opt.trees {
            let tree = (0..32)
                .find_map(|_| {
                    bag.fill(0);
                    for pool in &pools {
                        pool.sample(&mut stream, &mut bag);
                    }
                    trainer.grow(&bag, &mut stream)
                })
                .ok_or("SDMFLOW_RF_NO_SPLIT: 无法得到有效分裂，请检查类别和变量变化")?;
            node_count += tree.0.len();
            if node_count > 8_000_000 {
                return Err("SDMFLOW_RF_NODE_LIMIT".into());
            }
            // Out-of-bag predictions affect later bootstrap draws even if
            // callers request only final class probabilities.
            for (i, votes) in oob.chunks_exact_mut(classes).enumerate() {
                if bag[i] == 0 {
                    let label = tree.vote(&data.features[i]).ok_or("SDMFLOW_RF_TREE")?;
                    votes[label] += 1;
                }
                if votes.iter().any(|&v| v != 0) {
                    choose_max(votes, &mut stream);
                }
            }
            trees.push(tree);
        }
        Ok(Self {
            features,
            classes,
            binary,
            trees,
        })
    }

    pub fn votes(&self, x: &[f64]) -> Option<[usize; 64]> {
        if self.features != x.len()
            || !(2..=64).contains(&self.classes)
            || self.trees.is_empty()
            || x.iter().any(|v| !v.is_finite())
        {
            return None;
        }
        let mut tally = [0usize; 64];
        for t in &self.trees {
            match t.vote(x) {
                Some(c) if c < self.classes => tally[c] += 1,
                _ => return None,
            }
        }
        Some(tally)
    }
    pub fn classes(&self) -> usize {
        self.classes
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        let Some(tally) = self.votes(x) else {
            return f64::NAN;
        };
        if self.binary {
            tally[1] as f64 / self.trees.len() as f64
        } else {
            (0..self.classes).rev().max_by_key(|&i| tally[i]).unwrap() as f64
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegressionForest {
    #[serde(default)]
    boundary_repairs: usize,
    features: usize,
    trees: Vec<Ballot>,
    bounded: bool,
}

// Random choice among equally good candidates, with the same stream
// consumption for successive records and ties as the reference interface.
#[derive(Default)]
struct Choice {
    improvement: f64,
    ties: usize,
    split: Option<(usize, f64)>,
}

impl Choice {
    fn consider(&mut self, rng: &mut Sampler, gain: f64, col: usize, cut: f64) {
        if gain < self.improvement || !gain.is_finite() {
            return;
        }
        let u = unit(rng);
        if gain > self.improvement {
            self.improvement = gain;
            self.ties = 2;
        } else {
            self.ties = self.ties.max(1) + 1;
            if u >= 1. / self.ties as f64 {
                return;
            }
        }
        self.split = Some((col, cut));
    }
}

fn regression_split(
    d: &TrainingData,
    ids: &[usize],
    mean: f64,
    mtry: usize,
    rng: &mut Sampler,
) -> Option<(usize, f64, usize)> {
    let mut first = 0;
    let mut columns = (0..d.n_features()).collect::<Vec<_>>();
    let mut best = Choice::default();
    let n = ids.len();
    let total = mean * n as f64;
    let baseline = total * total / n as f64;
    for _ in 0..mtry {
        let col = columns.swap_remove((unit(rng) * columns.len() as f64) as usize);
        let value = |i: usize| d.features[i][col];
        let mut sorted = (0..ids.len()).collect::<Vec<_>>();
        order_column(&mut sorted, |i| value(ids[i]));
        first = sorted[0];
        for slot in &mut sorted {
            *slot = ids[*slot];
        }
        if value(sorted[0]) == value(sorted[n - 1]) {
            continue;
        }
        let (mut a, mut b) = (0., total);
        let mut candidate = Choice::default();
        for (j, pair) in sorted.windows(2).enumerate() {
            let y = d.labels[pair[0]];
            a += y;
            b -= y;
            let low = value(pair[0]);
            let high = value(pair[1]);
            if low >= high {
                continue;
            }
            let len = j + 1;
            let gain = a * a / len as f64 + b * b / (n - len) as f64 - baseline;
            let mid = 0.5 * low + 0.5 * high;
            candidate.consider(rng, gain, col, if mid >= high { low } else { mid });
        }
        let cut = candidate.split.map_or(0., |pair| pair.1);
        best.consider(rng, candidate.improvement, col, cut);
    }
    best.split
        .filter(|s| s.1.is_finite())
        .map(|(col, cut)| (col, cut, first))
}

// Keep the summation residual through division. Rounding the sum first
// may shift the mean by one ULP and change later gain ties.
fn training_mean(labels: &[f64]) -> f64 {
    let (mut total, mut error) = (0., 0.);
    for &y in labels {
        let next = total + y;
        error += if total.abs() >= y.abs() {
            (total - next) + y
        } else {
            (y - next) + total
        };
        total = next;
    }
    let n = labels.len() as f64;
    let center = total / n;
    center + ((-center).mul_add(n, total) + error) / n
}

impl RegressionForest {
    pub fn boundary_repairs(&self) -> usize {
        self.boundary_repairs
    }
    pub(crate) fn train(
        data: &TrainingData,
        bounded: bool,
        opt: &TreeOptions,
        seed: u64,
    ) -> Result<Self, String> {
        let features = data.n_features();
        opt.validate(features)?;
        if seed > i32::MAX as u64 {
            return Err("SDMFLOW_RF_SEED".into());
        }
        let mut stream = Sampler::new(seed);
        let size = data.n_samples();
        let mut centered = data.clone();
        let offset = training_mean(&data.labels);
        for label in &mut centered.labels {
            *label -= offset;
        }
        let data = &centered;
        let pool = Pool::new(data, None, size)?;
        let mtry = opt.mtry.unwrap_or((features / 3).max(1));
        let mut trees = Vec::with_capacity(opt.trees);
        let mut count = 0;
        let mut boundary_repairs = 0;
        for _ in 0..opt.trees {
            let root = (0..size)
                .map(|_| pool.draw(&mut stream))
                .collect::<Vec<_>>();
            let mut queue = VecDeque::from([(root.clone(), 0usize, 0usize)]);
            let mut nodes = Vec::new();
            while let Some((ids, depth, start)) = queue.pop_front() {
                count += 1;
                if count > 8_000_000 {
                    return Err("SDMFLOW_RF_NODE_LIMIT".into());
                }
                let mut mean = 0.;
                for (i, &id) in ids.iter().enumerate() {
                    mean = (mean * i as f64 + data.labels[id]) / (i + 1) as f64;
                }
                if !mean.is_finite() {
                    return Err("SDMFLOW_RF_MEAN".into());
                }
                let can_split = (depth == 0 || ids.len() > opt.min_leaf)
                    && opt.rf_depth_limit.is_none_or(|h| depth < h);
                if let Some((col, cut, first)) = can_split
                    .then(|| regression_split(data, &ids, mean, mtry, &mut stream))
                    .flatten()
                {
                    let (mut lower, mut upper): (Vec<_>, Vec<_>) =
                        ids.into_iter().partition(|&i| data.features[i][col] <= cut);
                    // With an exactly flat response the historical backend can
                    // choose a zero boundary outside the node. Its slot index
                    // refers to the current tree's bootstrap, never the test fold.
                    if lower.is_empty() {
                        boundary_repairs += 1;
                        lower.push(*root.get(start + first).ok_or("SDMFLOW_RF_INDEX")?);
                        upper.pop();
                    } else if upper.is_empty() {
                        boundary_repairs += 1;
                        upper.push(lower.pop().ok_or("SDMFLOW_RF_INDEX")?);
                    }
                    nodes.push(Step::Branch {
                        column: col,
                        boundary: cut,
                        left: nodes.len() + 1 + queue.len(),
                    });
                    let next = start + lower.len();
                    queue.push_back((lower, depth + 1, start));
                    queue.push_back((upper, depth + 1, next));
                } else {
                    nodes.push(Step::Mean(mean + offset));
                }
            }
            trees.push(Ballot(nodes));
        }
        Ok(Self {
            features,
            trees,
            bounded,
            boundary_repairs,
        })
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        if self.features != x.len() || self.trees.is_empty() || x.iter().any(|v| !v.is_finite()) {
            return f64::NAN;
        }
        let mut total = 0.;
        for t in &self.trees {
            match t.leaf(x) {
                Some(Step::Mean(y)) => total += y,
                _ => return f64::NAN,
            }
        }
        let mean = total / self.trees.len() as f64;
        if self.bounded {
            mean.clamp(0., 1.)
        } else {
            mean
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};

    #[test]
    fn mean_preserves_residual_before_division() {
        assert_eq!(super::training_mean(&[0.1; 3]), 0.1);
    }
    #[test]
    fn reference_regression_forest_matches_held_parameters() {
        let reference = include_str!("../../../../validation/fixtures/forest_regression.txt");
        assert_eq!(reference.lines().count(), 6);
        for line in reference.lines() {
            let mut fields = line.split_whitespace();
            let family = fields.next().unwrap();
            let mtry = fields.next().unwrap().parse::<usize>().unwrap();
            let target = fields
                .map(|v| v.parse::<f64>().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(target.len(), 90);
            let data = TrainingData {
                features: (0..90)
                    .map(|i| {
                        vec![
                            (i % 13) as f64,
                            ((7 * i + 2) % 19) as f64,
                            ((i * i + 5 * i) % 23) as f64,
                        ]
                    })
                    .collect(),
                variable_names: vec!["a".into(), "b".into(), "c".into()],
                labels: (0..90)
                    .map(|i| ((i * 13) % 17) as f64 / if family == "fraction" { 19. } else { 1. })
                    .collect(),
                weights: Some(
                    (0..90)
                        .map(|i| {
                            if family == "weighted" {
                                (1 + i % 4) as f64
                            } else {
                                1.
                            }
                        })
                        .collect(),
                ),
                fold_ids: None,
            };
            let opt = TreeOptions {
                trees: 25,
                rf_reference: true,
                mtry: Some(mtry),
                min_leaf: 5,
                ..Default::default()
            };
            let model = Fitted::other_options(
                "RF",
                &data,
                if family == "fraction" {
                    "relative"
                } else {
                    "count"
                },
                0.,
                &opt,
                42,
                &Default::default(),
            )
            .unwrap();
            for (x, y) in data.features.iter().zip(target) {
                let pred = model.predict(x);
                assert!(
                    (y - pred).abs() < 1e-12,
                    "{family} mtry {mtry} {x:?} {pred} vs {y}"
                );
            }
        }
    }

    #[test]
    fn reference_votes_for_all_training_rows() {
        let reference = include_str!("../../../../validation/fixtures/forest_votes.txt");
        for family in ["binary", "down", "weighted", "multi"] {
            for mtry in [1, 2] {
                let data = TrainingData {
                    features: (0..90)
                        .map(|i| {
                            vec![
                                (i % 13) as f64,
                                ((7 * i + 2) % 19) as f64,
                                ((i * i + 5 * i) % 23) as f64,
                            ]
                        })
                        .collect(),
                    variable_names: vec!["a".into(), "b".into(), "c".into()],
                    labels: (0..90)
                        .map(|i| {
                            if family == "multi" {
                                ((i * 31 + 3) % 17 % 3) as f64
                            } else {
                                f64::from((i * 31 + 3) % 17 < 6)
                            }
                        })
                        .collect(),
                    weights: Some(
                        (0..90)
                            .map(|i| {
                                if family == "weighted" {
                                    (1 + i % 4) as f64
                                } else {
                                    1.
                                }
                            })
                            .collect(),
                    ),
                    fold_ids: None,
                };
                let opt = TreeOptions {
                    trees: 25,
                    rf_reference: true,
                    mtry: Some(mtry),
                    min_leaf: if mtry == 1 { 1 } else { 5 },
                    depth: 20,
                    ..Default::default()
                };
                let name = if family == "down" { "RFd" } else { "RF" };
                let model = if family == "multi" {
                    Fitted::other_options(
                        name,
                        &data,
                        "multiclass",
                        0.,
                        &opt,
                        42,
                        &Default::default(),
                    )
                } else {
                    Fitted::binary_options(name, &data, 0., 0.025, &opt, 42, &Default::default())
                }
                .unwrap();
                let id = format!("{family}-{mtry} ");
                let expected = reference
                    .lines()
                    .filter(|line| line.starts_with(&id))
                    .map(|line| line.split_whitespace().last().unwrap().as_bytes())
                    .collect::<Vec<_>>();
                assert_eq!(expected.len(), 25);
                let Fitted::VoteForest(ref forest) = model else {
                    panic!("expected vote forest")
                };
                for (idx, tree) in forest.trees.iter().enumerate() {
                    let actual = data
                        .features
                        .iter()
                        .map(|x| tree.vote(x).unwrap() as u8 + b'0')
                        .collect::<Vec<_>>();
                    assert_eq!(
                        std::str::from_utf8(&actual).unwrap(),
                        std::str::from_utf8(expected[idx]).unwrap(),
                        "{id} tree {}",
                        idx + 1
                    );
                }
                if family != "multi" {
                    for (i, x) in data.features.iter().enumerate() {
                        let votes = expected.iter().filter(|row| row[i] == b'1').count();
                        assert_eq!(model.predict(x), votes as f64 / 25., "{id} observation {i}");
                    }
                }
            }
        }
    }
}
