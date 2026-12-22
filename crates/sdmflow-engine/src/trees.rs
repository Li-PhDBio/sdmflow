mod poisson;
use crate::model_trait::TrainingData;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct TreeOptions {
    pub trees: usize,
    pub cta_depth: usize,
    pub cta_min_split: usize,
    pub cta_min_leaf: usize,
    pub cta_cp: f64,
    pub cta_xval: usize,
    pub gbm_depth: usize,
    pub gbm_min_leaf: usize,
    pub gbm_subsample: f64,
    pub gbm_shrinkage: f64,
    pub depth: usize,
    pub min_leaf: usize,
    pub mtry: Option<usize>,
    pub shrinkage: f64,
    pub subsample: f64,
    pub lambda: f64,
    pub gamma: f64,
}
impl Default for TreeOptions {
    fn default() -> Self {
        Self {
            trees: 100,
            cta_depth: 30,
            cta_min_split: 20,
            cta_min_leaf: 7,
            cta_cp: 0.01,
            cta_xval: 10,
            gbm_depth: 1,
            gbm_min_leaf: 10,
            gbm_subsample: 0.5,
            gbm_shrinkage: 0.1,
            depth: 8,
            min_leaf: 3,
            mtry: None,
            shrinkage: 0.08,
            subsample: 0.8,
            lambda: 1.,
            gamma: 0.,
        }
    }
}
impl TreeOptions {
    pub(crate) fn validate(&self, p: usize) -> Result<(), String> {
        if !(1..=30).contains(&self.cta_depth)
            || self.cta_min_split < 2
            || self.cta_xval == 1
            || self.cta_xval > 50
            || self.cta_min_leaf == 0
            || !(0. ..=1.).contains(&self.cta_cp)
            || !(1..=20).contains(&self.gbm_depth)
            || self.gbm_min_leaf == 0
            || !(self.gbm_subsample > 0. && self.gbm_subsample <= 1.)
            || !(0. < self.gbm_shrinkage && self.gbm_shrinkage <= 1.)
            || !(1..=2000).contains(&self.trees)
            || !(1..=20).contains(&self.depth)
            || self.min_leaf == 0
            || self.mtry.is_some_and(|m| m == 0 || m > p)
            || !(0. < self.shrinkage && self.shrinkage <= 1.)
            || !(self.subsample > 0. && self.subsample <= 1.)
            || !self.lambda.is_finite()
            || self.lambda < 0.
            || !self.gamma.is_finite()
            || self.gamma < 0.
        {
            return Err("SDMFLOW_INVALID_TREE_PARAMETERS".into());
        }
        Ok(())
    }
}
struct Rng(u64);
impl Rng {
    fn index(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        (((z ^ (z >> 31)) as u128 * limit as u128) >> 64) as usize
    }
    fn shuffle(&mut self, v: &mut [usize]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.index(i + 1))
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
enum Node {
    Leaf(f64),
    Split {
        feature: usize,
        threshold: f64,
        low: Box<Node>,
        high: Box<Node>,
    },
}
impl Node {
    fn prune(&mut self, x: &[Vec<f64>], y: &[f64], w: &[f64], ids: &[usize], penalty: f64) -> f64 {
        let pos = ids.iter().map(|&i| y[i] * w[i]).sum::<f64>();
        let total = ids.iter().map(|&i| w[i]).sum::<f64>();
        let cost = pos.min(total - pos) + penalty;
        if let Self::Split {
            feature,
            threshold,
            low,
            high,
        } = self
        {
            let (a, b): (Vec<_>, Vec<_>) = ids
                .iter()
                .copied()
                .partition(|&i| x[i][*feature] <= *threshold);
            let subtree = low.prune(x, y, w, &a, penalty) + high.prune(x, y, w, &b, penalty);
            if subtree < cost - 1e-12 {
                return subtree;
            }
            *self = Self::Leaf(pos / total);
        }
        cost
    }
    fn value(&self, x: &[f64]) -> f64 {
        match self {
            Self::Leaf(y) => *y,
            Self::Split {
                feature,
                threshold,
                low,
                high,
            } => {
                if x[*feature] <= *threshold {
                    low.value(x)
                } else {
                    high.value(x)
                }
            }
        }
    }
}

struct Criterion<'a> {
    x: &'a [Vec<f64>],
    sum: &'a [f64],
    mass: &'a [f64],
    hessian: Option<&'a [f64]>,
    mtry: usize,
    depth: usize,
    min: usize,
    min_split: usize,
    poisson: bool,
    lambda: f64,
    gamma: f64,
}
fn poisson_deviance(v: f64, mu: f64) -> f64 {
    if v <= 0. {
        2. * mu
    } else {
        2. * (v * (v / mu).ln() + mu - v)
    }
}
fn quality(s: f64, w: f64, lambda: f64) -> f64 {
    if w <= 0. {
        0.
    } else {
        s * s / (w + lambda)
    }
}
impl Criterion<'_> {
    fn fit(&self, rng: &mut Rng, ids: &mut [usize], depth: usize) -> Node {
        let sum = ids.iter().map(|&i| self.sum[i]).sum::<f64>();
        let mass = ids.iter().map(|&i| self.mass[i]).sum::<f64>();
        let leaf = || {
            let denom = self
                .hessian
                .map(|h| ids.iter().map(|&i| h[i]).sum::<f64>())
                .unwrap_or(mass);
            Node::Leaf(if denom <= 1e-14 {
                0.
            } else {
                sum / (denom + self.lambda)
            })
        };
        if depth >= self.depth
            || ids.len() < self.min_split
            || ids.len() / 2 < self.min
            || mass <= 1e-12
        {
            return leaf();
        }
        let mut cols = (0..self.x[0].len()).collect::<Vec<_>>();
        if self.mtry < cols.len() {
            rng.shuffle(&mut cols);
            cols.truncate(self.mtry);
        }
        let tip = leaf();
        let objective = |s: f64, w: f64| {
            if self.poisson {
                if s <= 0. {
                    0.
                } else {
                    s * (s / w).ln()
                }
            } else {
                quality(s, w, self.lambda)
            }
        };
        let parent = objective(sum, mass);
        let mut best = None;
        let mut improvement = self.gamma + 1e-12;
        for feature in cols {
            ids.sort_unstable_by(|&a, &b| self.x[a][feature].total_cmp(&self.x[b][feature]));
            let mut left_sum = 0.;
            let mut left_mass = 0.;
            for (index, pair) in ids.windows(2).enumerate() {
                left_sum += self.sum[pair[0]];
                left_mass += self.mass[pair[0]];
                if index + 1 < self.min
                    || ids.len() - index - 1 < self.min
                    || left_mass <= 1e-12
                    || mass - left_mass <= 1e-12
                {
                    continue;
                }
                let lo = self.x[pair[0]][feature];
                let hi = self.x[pair[1]][feature];
                if lo >= hi {
                    continue;
                }
                let gain = objective(left_sum, left_mass)
                    + objective(sum - left_sum, mass - left_mass)
                    - parent;
                if gain > improvement {
                    improvement = gain;
                    let mid = lo * 0.5 + hi * 0.5;
                    best = Some((feature, if mid >= hi { lo } else { mid }));
                }
            }
        }
        let Some((feature, threshold)) = best else {
            return tip;
        };
        let mut start = 0;
        for i in 0..ids.len() {
            if self.x[ids[i]][feature] <= threshold {
                ids.swap(i, start);
                start += 1;
            }
        }
        if start == 0 || start == ids.len() {
            return tip;
        }
        let (a, b) = ids.split_at_mut(start);
        Node::Split {
            feature,
            threshold,
            low: Box::new(self.fit(rng, a, depth + 1)),
            high: Box::new(self.fit(rng, b, depth + 1)),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Trees {
    algorithm: String,
    options: TreeOptions,
    features: usize,
    base: Option<f64>,
    #[serde(default)]
    numeric: bool,
    forest: Vec<Node>,
}
fn logistic(x: f64) -> f64 {
    1. / (1. + (-x).exp())
}
impl Trees {
    pub fn train(
        name: &str,
        d: &TrainingData,
        opt: &TreeOptions,
        seed: u64,
    ) -> Result<Self, String> {
        Self::fit(name, d, opt, seed, false)
    }
    pub(crate) fn regression(
        name: &str,
        d: &TrainingData,
        opt: &TreeOptions,
        seed: u64,
    ) -> Result<Self, String> {
        Self::fit(name, d, opt, seed, true)
    }
    fn fit(
        name: &str,
        d: &TrainingData,
        opt: &TreeOptions,
        seed: u64,
        numeric: bool,
    ) -> Result<Self, String> {
        let p = d.n_features();
        let n = d.n_samples();
        opt.validate(p)?;
        let mut rng = Rng(seed);
        let mut forest = Vec::new();
        let mut base = None;
        let weights = d.weights.clone().unwrap_or_else(|| vec![1.; n]);
        if weights.len() != n || weights.iter().any(|&v| !v.is_finite() || v <= 0.) {
            return Err("SDMFLOW_INVALID_WEIGHT".into());
        }
        let mut rows = (0..n).collect::<Vec<_>>();
        let target: Vec<_> = d.labels.iter().zip(&weights).map(|(y, w)| y * w).collect();
        if matches!(name, "CTA" | "RF" | "RFd") {
            let cta = name == "CTA";
            let mtry = if cta {
                p
            } else {
                opt.mtry.unwrap_or(((p as f64).sqrt() as usize).max(1))
            };
            let one = rows
                .iter()
                .copied()
                .filter(|&i| d.labels[i] > 0.)
                .collect::<Vec<_>>();
            let zero = rows
                .iter()
                .copied()
                .filter(|&i| d.labels[i] == 0.)
                .collect::<Vec<_>>();
            let size = one.len().min(zero.len());
            let criterion = Criterion {
                x: &d.features,
                sum: &target,
                mass: &weights,
                hessian: None,
                poisson: numeric && cta,
                mtry,
                depth: if cta { opt.cta_depth } else { opt.depth },
                min: if cta { opt.cta_min_leaf } else { opt.min_leaf },
                min_split: if cta { opt.cta_min_split } else { 2 },
                lambda: 0.,
                gamma: 0.,
            };
            for _ in 0..if cta { 1 } else { opt.trees } {
                let mut indices = match name {
                    "CTA" => rows.clone(),
                    "RFd" => (0..size)
                        .flat_map(|_| [one[rng.index(one.len())], zero[rng.index(zero.len())]])
                        .collect(),
                    _ => (0..n).map(|_| rng.index(n)).collect(),
                };
                let mut tree = criterion.fit(&mut rng, &mut indices, 0);
                if cta && numeric {
                    tree = poisson::prune(tree, &criterion, &d.labels, opt, seed);
                } else if cta {
                    let pos = target.iter().sum::<f64>();
                    tree.prune(
                        &d.features,
                        &d.labels,
                        &weights,
                        &indices,
                        opt.cta_cp * pos.min(weights.iter().sum::<f64>() - pos),
                    );
                }
                forest.push(tree);
            }
        } else if matches!(name, "GBM" | "XGBOOST") {
            let second = name == "XGBOOST";
            let pi =
                (target.iter().sum::<f64>() / weights.iter().sum::<f64>()).clamp(1e-8, 1. - 1e-8);
            let initial = if numeric {
                target.iter().sum::<f64>() / weights.iter().sum::<f64>()
            } else {
                (pi / (1. - pi)).ln()
            };
            base = Some(initial);
            let mut eta = vec![initial; n];
            let fraction = if second {
                opt.subsample
            } else {
                opt.gbm_subsample
            };
            let shrinkage = if second {
                opt.shrinkage
            } else {
                opt.gbm_shrinkage
            };
            let count = ((fraction * n as f64).round() as usize).clamp(1, n);
            for _ in 0..opt.trees {
                let mut gradient = Vec::with_capacity(n);
                let mut hessian = Vec::with_capacity(n);
                for i in 0..n {
                    let mu = if numeric { eta[i] } else { logistic(eta[i]) };
                    gradient.push(weights[i] * (d.labels[i] - mu));
                    hessian.push(if numeric {
                        weights[i]
                    } else {
                        weights[i] * (mu * (1. - mu)).max(1e-8)
                    });
                }
                rng.shuffle(&mut rows);
                let criterion = Criterion {
                    x: &d.features,
                    sum: &gradient,
                    mass: if second { &hessian } else { &weights },
                    hessian: Some(&hessian),
                    poisson: false,
                    mtry: if second { opt.mtry.unwrap_or(p) } else { p },
                    depth: if second { opt.depth } else { opt.gbm_depth },
                    min: if second {
                        opt.min_leaf
                    } else {
                        opt.gbm_min_leaf
                    },
                    min_split: 2,
                    lambda: if second { opt.lambda } else { 0. },
                    gamma: if second { 2. * opt.gamma } else { 0. },
                };
                let tree = criterion.fit(&mut rng, &mut rows[..count], 0);
                for (i, row) in d.features.iter().enumerate() {
                    eta[i] += shrinkage * tree.value(row);
                    if !eta[i].is_finite() {
                        return Err("SDMFLOW_NONFINITE_TREE".into());
                    }
                }
                forest.push(tree);
            }
        } else {
            return Err("SDMFLOW_UNSUPPORTED_TREE".into());
        }
        Ok(Self {
            algorithm: name.into(),
            options: opt.clone(),
            features: p,
            base,
            numeric,
            forest,
        })
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        if x.len() != self.features || self.forest.is_empty() {
            return f64::NAN;
        }
        let s = self.forest.iter().map(|t| t.value(x)).sum::<f64>();
        if self.numeric {
            return match self.base {
                Some(v) => {
                    v + s * if self.algorithm == "GBM" {
                        self.options.gbm_shrinkage
                    } else {
                        self.options.shrinkage
                    }
                }
                None => s / self.forest.len() as f64,
            };
        }
        match self.base {
            Some(start) => logistic(
                start
                    + (if self.algorithm == "GBM" {
                        self.options.gbm_shrinkage
                    } else {
                        self.options.shrinkage
                    }) * s,
            ),
            None => (s / self.forest.len() as f64).clamp(0., 1.),
        }
    }
}
