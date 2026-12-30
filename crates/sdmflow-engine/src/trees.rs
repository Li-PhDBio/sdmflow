mod forest;
pub use forest::{RegressionForest, VoteForest};
mod gbm;
mod histogram;
pub(crate) mod poisson;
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
    pub gbm_cv_folds: usize,
    pub xgb_histogram: bool,
    pub rf_reference: bool,
    pub rf_depth_limit: Option<usize>,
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
            gbm_cv_folds: 0,
            xgb_histogram: false,
            rf_reference: false,
            rf_depth_limit: None,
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
            || self.gbm_cv_folds == 1
            || self.gbm_cv_folds > 10
            || !(1..=2500).contains(&self.trees)
            || !(1..=20).contains(&self.depth)
            || self
                .rf_depth_limit
                .is_some_and(|depth| !(1..=64).contains(&depth))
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
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn index(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        (((z ^ (z >> 31)) as u128 * limit as u128) >> 64) as usize
    }
    pub(crate) fn shuffle(&mut self, v: &mut [usize]) {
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
    log_link: bool,
    capped: bool,
    min_mass: f64,
    bounds: Option<&'a [Vec<f64>]>,
    strict_cut: bool,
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
fn below_min_mass(mass: f64, minimum: f64, histogram: bool) -> bool {
    if histogram {
        (mass as f32) < minimum as f32
    } else {
        mass < minimum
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
    fn midpoint(&self, lo: f64, hi: f64) -> f64 {
        let mid = lo * 0.5 + hi * 0.5;
        // gbm 左枝使用严格小于。训练时转换边界，保留已有模型的 <= 语义。
        if self.strict_cut {
            mid.next_down().max(lo)
        } else if mid >= hi {
            lo
        } else {
            mid
        }
    }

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
                let change = sum / (denom + self.lambda);
                if self.capped {
                    change.clamp(-0.7, 0.7)
                } else if self.log_link {
                    (1. + change).max(1e-12).ln().clamp(-19., 19.)
                } else {
                    change
                }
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
                if self.capped {
                    let value = (s / (w + self.lambda)).clamp(-0.7, 0.7);
                    2. * value * s - (w + self.lambda) * value * value
                } else {
                    quality(s, w, self.lambda)
                }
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
                    || below_min_mass(left_mass, self.min_mass, self.bounds.is_some())
                    || below_min_mass(mass - left_mass, self.min_mass, self.bounds.is_some())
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
                // Histogram split priorities are single precision. Keep the first
                // predictor on symmetric splits even when f64 sums round apart.
                let gain = if self.bounds.is_some() {
                    (gain as f32) as f64
                } else {
                    gain
                };
                if gain > improvement {
                    let cut = if let Some(columns) = self.bounds {
                        let bounds = &columns[feature];
                        let Some(&limit) = bounds.get(bounds.partition_point(|&b| b < lo)) else {
                            continue;
                        };
                        if limit >= hi {
                            continue;
                        }
                        limit
                    } else {
                        self.midpoint(lo, hi)
                    };
                    improvement = gain;
                    best = Some((feature, cut));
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
    #[serde(default)]
    log_link: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cv_loss: Option<f64>,
    forest: Vec<Node>,
}
fn logistic(x: f64) -> f64 {
    1. / (1. + (-x).exp())
}
impl Trees {
    pub fn gbm_selection(&self) -> Option<(usize, f64)> {
        self.cv_loss.map(|loss| (self.forest.len(), loss))
    }
    pub fn train(
        name: &str,
        d: &TrainingData,
        opt: &TreeOptions,
        seed: u64,
    ) -> Result<Self, String> {
        Self::fit(name, d, opt, seed, false, false)
    }
    pub(crate) fn regression(
        name: &str,
        d: &TrainingData,
        opt: &TreeOptions,
        seed: u64,
        counts: bool,
    ) -> Result<Self, String> {
        Self::fit(
            name,
            d,
            opt,
            seed,
            true,
            counts && matches!(name, "XGBOOST" | "GBM"),
        )
    }
    fn fit(
        name: &str,
        d: &TrainingData,
        opt: &TreeOptions,
        seed: u64,
        numeric: bool,
        log_link: bool,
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
        if name == "GBM" && opt.gbm_cv_folds > 0 {
            let (best, loss) = gbm::select(d, opt, seed, numeric, log_link)?;
            let mut cfg = opt.clone();
            cfg.trees = best;
            cfg.gbm_cv_folds = 0;
            let mut selected = Self::fit(name, d, &cfg, seed, numeric, log_link)?;
            selected.options = opt.clone();
            selected.cv_loss = Some(loss);
            return Ok(selected);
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
                log_link: false,
                capped: false,
                min_mass: 0.,
                bounds: None,
                strict_cut: false,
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
                if cta {
                    tree = poisson::prune(tree, &criterion, &d.labels, opt, seed);
                }
                forest.push(tree);
            }
        } else if matches!(name, "GBM" | "XGBOOST") {
            let second = name == "XGBOOST";
            let pi =
                (target.iter().sum::<f64>() / weights.iter().sum::<f64>()).clamp(1e-8, 1. - 1e-8);
            let initial = if log_link {
                let avg = target.iter().sum::<f64>() / weights.iter().sum::<f64>();
                if avg <= 0. {
                    return Ok(Self {
                        algorithm: name.into(),
                        options: opt.clone(),
                        features: p,
                        base: None,
                        numeric,
                        log_link: false,
                        cv_loss: None,
                        forest: vec![Node::Leaf(0.)],
                    });
                }
                avg.ln()
            } else if numeric {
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
            let mut bag_rng = (!second && !numeric).then(|| crate::sampling::Sampler::new(seed));
            let size = fraction * n as f64;
            let count = if bag_rng.is_some() {
                size.floor()
            } else {
                size.round()
            };
            let count = (count as usize).clamp(1, n);
            let cuts = if second && opt.xgb_histogram {
                Some(histogram::cuts(&d.features, &weights, p)?)
            } else {
                None
            };
            let mut orders = Vec::new();
            if !second && opt.gbm_depth > 1 {
                if n.saturating_mul(p) > 32_000_000 {
                    return Err("SDMFLOW_GBM_ORDER_LIMIT".into());
                }
                for col in 0..p {
                    let mut order = rows.clone();
                    order.sort_unstable_by(|&a, &b| {
                        d.features[a][col].total_cmp(&d.features[b][col])
                    });
                    orders.push(order);
                }
            }
            for _ in 0..opt.trees {
                let mut gradient = Vec::with_capacity(n);
                let mut hessian = Vec::with_capacity(n);
                for i in 0..n {
                    let mu = if log_link {
                        eta[i].clamp(-60., 60.).exp()
                    } else if numeric {
                        eta[i]
                    } else {
                        logistic(eta[i])
                    };
                    gradient.push(weights[i] * (d.labels[i] - mu));
                    hessian.push(if log_link {
                        weights[i] * mu * if second { 0.7f64.exp() } else { 1. }
                    } else if numeric {
                        weights[i]
                    } else {
                        weights[i] * (mu * (1. - mu)).max(1e-8)
                    });
                }
                if let Some(bag_rng) = &mut bag_rng {
                    gbm::sample(bag_rng, &mut rows, count);
                } else {
                    rng.shuffle(&mut rows);
                }
                let criterion = Criterion {
                    x: &d.features,
                    sum: &gradient,
                    mass: if second { &hessian } else { &weights },
                    hessian: Some(&hessian),
                    poisson: false,
                    log_link,
                    capped: log_link && second,
                    bounds: cuts.as_deref(),
                    strict_cut: bag_rng.is_some(),
                    min_mass: if (log_link || opt.xgb_histogram) && second {
                        1.
                    } else {
                        0.
                    },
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
                let tree = if orders.is_empty() {
                    criterion.fit(&mut rng, &mut rows[..count], 0)
                } else {
                    gbm::grow(&criterion, &orders, &rows[..count])
                };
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
            log_link,
            forest,
            cv_loss: None,
        })
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        if x.len() != self.features || self.forest.is_empty() {
            return f64::NAN;
        }
        let s = self.forest.iter().map(|t| t.value(x)).sum::<f64>();
        if self.numeric {
            let value = match self.base {
                Some(v) => {
                    v + s * if self.algorithm == "GBM" {
                        self.options.gbm_shrinkage
                    } else {
                        self.options.shrinkage
                    }
                }
                None => s / self.forest.len() as f64,
            };
            return if self.log_link { value.exp() } else { value };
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClassBoost {
    features: usize,
    intercepts: Vec<f64>,
    shrinkage: f64,
    rounds: Vec<Vec<Node>>,
}
impl ClassBoost {
    pub(crate) fn train(
        d: &TrainingData,
        k: usize,
        o: &TreeOptions,
        seed: u64,
    ) -> Result<Self, String> {
        let n = d.n_samples();
        if n.saturating_mul(k) > 8_000_000 || k * o.trees > 32_000 {
            return Err("SDMFLOW_CLASS_BOOST_LIMIT".into());
        }
        let mut rng = Rng(seed);
        let w = d.weights.clone().unwrap_or_else(|| vec![1.; n]);
        let mut intercepts = vec![0.; k];
        for i in 0..n {
            intercepts[d.labels[i] as usize] += w[i];
        }
        let total = w.iter().sum::<f64>();
        for a in &mut intercepts {
            *a = (*a / total).ln();
        }
        let center = intercepts.iter().sum::<f64>() / k as f64;
        for a in &mut intercepts {
            *a -= center;
        }
        let mut logits = intercepts.repeat(n);
        let mut probabilities = logits.clone();
        let mut indices = (0..n).collect::<Vec<_>>();
        let count = ((n as f64 * o.subsample).round() as usize).clamp(1, n);
        let mut gradient = vec![0.; n];
        let mut hessian = vec![0.; n];
        let mut rounds = Vec::new();
        for _ in 0..o.trees {
            probabilities.copy_from_slice(&logits);
            for p in probabilities.chunks_exact_mut(k) {
                crate::net::softmax(p);
            }
            let mut fitted = Vec::with_capacity(k);
            for cls in 0..k {
                for i in 0..n {
                    let p = probabilities[i * k + cls];
                    gradient[i] = w[i] * (f64::from(d.labels[i] == cls as f64) - p);
                    hessian[i] = (2. * p * (1. - p) * w[i]).max(1e-16);
                }
                if count < n {
                    rng.shuffle(&mut indices)
                }
                let criterion = Criterion {
                    x: &d.features,
                    sum: &gradient,
                    mass: &hessian,
                    hessian: Some(&hessian),
                    mtry: o.mtry.unwrap_or(d.n_features()),
                    depth: o.depth,
                    min: o.min_leaf,
                    min_split: 2,
                    poisson: false,
                    log_link: false,
                    capped: false,
                    min_mass: 1.,
                    bounds: None,
                    strict_cut: false,
                    lambda: o.lambda,
                    gamma: 2. * o.gamma,
                };
                let tree = criterion.fit(&mut rng, &mut indices[..count], 0);
                for i in 0..n {
                    logits[i * k + cls] += o.shrinkage * tree.value(&d.features[i]);
                    if !logits[i * k + cls].is_finite() {
                        return Err("SDMFLOW_NONFINITE_TREE".into());
                    }
                }
                fitted.push(tree);
            }
            rounds.push(fitted)
        }
        Ok(Self {
            features: d.n_features(),
            intercepts,
            shrinkage: o.shrinkage,
            rounds,
        })
    }
    pub fn predict(&self, x: &[f64]) -> f64 {
        if x.len() != self.features || self.intercepts.is_empty() {
            return f64::NAN;
        }
        let mut logits = self.intercepts.clone();
        for group in &self.rounds {
            if group.len() != logits.len() {
                return f64::NAN;
            }
            for (value, tree) in logits.iter_mut().zip(group) {
                *value += self.shrinkage * tree.value(x);
            }
        }
        crate::net::best_class(&logits)
    }
}

#[cfg(test)]
mod gbm_tests {
    use super::*;
    fn splits(node: &Node) -> usize {
        match node {
            Node::Leaf(_) => 0,
            Node::Split { low, high, .. } => 1 + splits(low) + splits(high),
        }
    }
    #[test]
    fn histogram_child_weight_rounds_before_testing_the_threshold() {
        let probability = 0.5000804352028507;
        let mass = 4. * probability * (1. - probability);
        assert!(below_min_mass(mass, 1., false));
        assert!(!below_min_mass(mass, 1., true));
        assert!(below_min_mass(0.99999, 1., true));
    }
    #[test]
    fn cv_limits_gbm_splits_and_selects_a_replayable_prefix() {
        let mut data = TrainingData {
            features: (0..120).map(|i| vec![i as f64, (i % 9) as f64]).collect(),
            labels: (0..120).map(|i| f64::from(i % 11 > 4)).collect(),
            variable_names: vec!["x".into(), "y".into()],
            weights: None,
            fold_ids: None,
        };
        let mut o = TreeOptions {
            trees: 60,
            gbm_cv_folds: 3,
            gbm_depth: 4,
            gbm_min_leaf: 2,
            ..Default::default()
        };
        for family in ["binary", "count", "relative"] {
            let train = |d: &TrainingData, o: &TreeOptions| {
                Trees::fit("GBM", d, o, 42, family != "binary", family == "count").unwrap()
            };
            let model = train(&data, &o);
            let (n, loss) = model.gbm_selection().unwrap();
            assert!(n >= 1 && n <= o.trees && loss.is_finite());
            assert_eq!(n, model.forest.len());
            assert!(model.forest.iter().all(|node| splits(node) <= 4));
            let replay = train(
                &data,
                &TreeOptions {
                    gbm_cv_folds: 0,
                    trees: n,
                    ..o.clone()
                },
            );
            for row in &data.features {
                assert_eq!(model.predict(row), replay.predict(row));
            }
        }
        data.labels.fill(0.);
        assert!(Trees::train("GBM", &data, &o, 42).is_err());
        o.gbm_cv_folds = 1;
        assert!(o.validate(2).is_err());
    }
}
