use crate::{
    model_trait::TrainingData,
    models::Fitted,
    net::Network,
    splines::Spline,
    trees::{Rng, TreeOptions, Trees},
};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClassTree {
    Leaf(usize),
    Split {
        j: usize,
        cut: f64,
        low: Box<ClassTree>,
        high: Box<ClassTree>,
    },
}
impl ClassTree {
    pub fn predict(&self, x: &[f64]) -> usize {
        match self {
            Self::Leaf(i) => *i,
            Self::Split { j, cut, low, high } => {
                if x[*j] < *cut {
                    low.predict(x)
                } else {
                    high.predict(x)
                }
            }
        }
    }
    fn grow(
        d: &TrainingData,
        ids: &[usize],
        counts: Vec<f64>,
        w: &[f64],
        o: &TreeOptions,
        penalty: f64,
        depth: usize,
        rng: &mut Option<Rng>,
    ) -> (ClassTree, f64) {
        let total = counts.iter().sum::<f64>();
        let (mode, &largest) = counts
            .iter()
            .enumerate()
            .rev()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .unwrap();
        let cost = (total - largest) + penalty;
        let leaf = (ClassTree::Leaf(mode), cost);
        if ids.len() < o.cta_min_split
            || ids.len() / 2 < o.cta_min_leaf
            || depth >= o.cta_depth.min(30)
            || cost <= 2. * penalty
        {
            return leaf;
        }
        let square = counts.iter().map(|c| c * c).sum::<f64>();
        let mut best = 1e-10;
        let mut split = None;
        let mut features = (0..d.n_features()).collect::<Vec<_>>();
        if let Some(random) = rng {
            random.shuffle(&mut features);
            features.truncate(
                o.mtry
                    .unwrap_or(((d.n_features() as f64).sqrt() as usize).max(1)),
            );
        }
        for j in features {
            let mut sorted = ids.to_vec();
            sorted.sort_unstable_by(|&a, &b| d.features[a][j].total_cmp(&d.features[b][j]));
            let mut left = vec![0.; counts.len()];
            let (mut ls, mut rs, mut mass) = (0., square, 0.);
            for (i, pair) in sorted.windows(2).enumerate() {
                let row = pair[0];
                let cls = d.labels[row] as usize;
                ls += 2. * left[cls] * w[row] + w[row] * w[row];
                rs += w[row] * w[row] - 2. * (counts[cls] - left[cls]) * w[row];
                left[cls] += w[row];
                mass += w[row];
                if i + 1 < o.cta_min_leaf || sorted.len() - i - 1 < o.cta_min_leaf {
                    continue;
                }
                let (lo, hi) = (d.features[row][j], d.features[pair[1]][j]);
                if lo >= hi {
                    continue;
                }
                let gain = ls / mass + rs / (total - mass) - square / total;
                if gain > best + 1e-10 {
                    best = gain;
                    let cut = lo * 0.5 + hi * 0.5;
                    split = Some((j, if cut <= lo { hi } else { cut }, left.clone()));
                }
            }
        }
        let Some((j, cut, l)) = split else {
            return leaf;
        };
        let right = counts.iter().zip(&l).map(|(c, a)| c - a).collect();
        let (a, b): (Vec<_>, Vec<_>) = ids.iter().copied().partition(|&i| d.features[i][j] < cut);
        let (low, c1) = Self::grow(d, &a, l, w, o, penalty, depth + 1, rng);
        let (high, c2) = Self::grow(d, &b, right, w, o, penalty, depth + 1, rng);
        if rng.is_none() && c1 + c2 >= cost - 1e-10 {
            return leaf;
        }
        (
            ClassTree::Split {
                j,
                cut,
                low: Box::new(low),
                high: Box::new(high),
            },
            c1 + c2,
        )
    }
    fn forest(data: &TrainingData, k: usize, o: &TreeOptions, seed: u64) -> Vec<Self> {
        let n = data.n_samples();
        let mut opt = o.clone();
        opt.cta_depth = o.depth;
        opt.cta_min_leaf = o.min_leaf;
        opt.cta_min_split = 2;
        let w = data.weights.clone().unwrap_or_else(|| vec![1.; n]);
        let mut rng = Some(Rng(seed));
        (0..o.trees)
            .map(|_| {
                let mut counts = vec![0.; k];
                let ids = (0..n)
                    .map(|_| {
                        let i = rng.as_mut().unwrap().index(n);
                        counts[data.labels[i] as usize] += w[i];
                        i
                    })
                    .collect::<Vec<_>>();
                Self::grow(data, &ids, counts, &w, &opt, 0., 0, &mut rng).0
            })
            .collect()
    }
    fn create(data: &TrainingData, k: usize, o: &TreeOptions, seed: u64) -> Self {
        let w = data
            .weights
            .clone()
            .unwrap_or_else(|| vec![1.; data.n_samples()]);
        crate::trees::poisson::prune_class_tree(data, k, &w, o, seed, |ids| {
            let mut counts = vec![0.; k];
            for &i in ids {
                counts[data.labels[i] as usize] += w[i];
            }
            Self::grow(data, ids, counts, &w, o, 0., 0, &mut None).0
        })
    }
}
impl Fitted {
    pub fn outcome(
        algo: &str,
        d: &TrainingData,
        family: &str,
        alpha: f64,
        tree: &TreeOptions,
        seed: u64,
    ) -> Result<Self> {
        Self::other_options(algo, d, family, alpha, tree, seed, &Default::default())
    }
    pub fn other_options(
        algo: &str,
        d: &TrainingData,
        family: &str,
        alpha: f64,
        tree: &TreeOptions,
        seed: u64,
        params: &crate::options::Parameters,
    ) -> Result<Self> {
        params.validate()?;
        let n = d.n_samples();
        if n < 2
            || d.n_features() == 0
            || d.features.len() != n
            || d.features
                .iter()
                .any(|r| r.len() != d.n_features() || r.iter().any(|x| !x.is_finite()))
            || d.weights
                .as_ref()
                .is_some_and(|w| w.len() != n || w.iter().any(|v| !v.is_finite() || *v <= 0.))
            || !alpha.is_finite()
            || alpha < 0.
        {
            return Err("SDMFLOW_BAD_TRAINING".into());
        }
        tree.validate(d.n_features())?;
        if d.labels.iter().any(|&y| {
            !y.is_finite()
                || y < 0.
                || match family {
                    "count" => y.fract() != 0.,
                    "relative" => y > 1.,
                    "abundance" => false,
                    "multiclass" | "ordinal" => y.fract() != 0. || y >= 64.,
                    _ => true,
                }
        }) {
            return Err("SDMFLOW_INVALID_OUTCOME".into());
        }
        if matches!(family, "multiclass" | "ordinal") {
            let ordered = family == "ordinal";
            let k = d.labels.iter().copied().fold(0., f64::max) as usize + 1;
            if k < 2 || (0..k).any(|j| !d.labels.contains(&(j as f64))) {
                return Err("SDMFLOW_MISSING_CLASS".into());
            }
            if algo == "MARS" {
                let children = Spline::categorical(d, k, params.mars_penalty)?
                    .into_iter()
                    .map(Self::Spline)
                    .collect();
                return Ok(Self::Categories {
                    ordered: false,
                    children,
                });
            }
            if algo == "DNN" {
                return Ok(Self::ClassNetwork(Network::fit_outputs(
                    d, true, seed, params, false, k,
                )?));
            }
            if algo == "XGBOOST" {
                return Ok(Self::ClassBoost(crate::trees::ClassBoost::train(
                    d, k, tree, seed,
                )?));
            }
            if algo == "RF" && tree.rf_reference {
                return Ok(Self::VoteForest(crate::trees::VoteForest::train(
                    d, k, false, false, tree, seed,
                )?));
            }
            if algo == "RF" {
                return Ok(Self::ClassForest {
                    classes: k,
                    trees: ClassTree::forest(d, k, tree, seed),
                });
            }
            if algo == "CTA" {
                return Ok(Self::Classifier(ClassTree::create(d, k, tree, seed)));
            }
            if !matches!(algo, "RF" | "FDA" | "DNN" | "MARS" | "XGBOOST")
                && !(ordered && matches!(algo, "GLM" | "GAM"))
            {
                return Err(format!("SDMFLOW_UNSUPPORTED_CLASSIFIER: {algo}"));
            }
            if ordered && params.ordinal_method == "link" && matches!(algo, "GLM" | "GAM") {
                let mut training = d.clone();
                training.labels = d.labels.iter().map(|&y| f64::from(y > 0.)).collect();
                let regression = Spline::family(
                    &training,
                    algo,
                    if algo == "GLM" {
                        alpha
                    } else {
                        params.penalty(algo)
                    },
                    "ordinal_link",
                )?;
                return Ok(Self::OrdinalLink {
                    regression,
                    classes: k,
                });
            }
            let mut children = Vec::new();
            let mut working = d.clone();
            for cls in 0..if ordered { k - 1 } else { k } {
                working.labels = d
                    .labels
                    .iter()
                    .map(|&y| {
                        f64::from(if ordered {
                            y > cls as f64
                        } else {
                            y == cls as f64
                        })
                    })
                    .collect();
                children.push(Self::binary_options(
                    algo,
                    &working,
                    alpha,
                    0.025,
                    tree,
                    seed.wrapping_add(cls as u64),
                    params,
                )?);
            }
            return Ok(Self::Categories { ordered, children });
        }
        match algo {
            "GLM" | "GAM" | "MARS" => Ok(Self::Spline(Spline::family(
                d,
                algo,
                if algo == "GLM" {
                    alpha
                } else {
                    params.penalty(algo)
                },
                family,
            )?)),
            "RF" if tree.rf_reference => Ok(Self::RegressionForest(
                crate::trees::RegressionForest::train(d, family == "relative", tree, seed)?,
            )),
            "CTA" | "RF" | "GBM" | "XGBOOST" => Ok(Self::ContinuousTrees {
                tree: Trees::regression(algo, d, tree, seed, family == "count")?,
                bounded: family == "relative",
            }),
            "DNN" => {
                let mut temp = d.clone();
                let low = d.labels.iter().copied().fold(f64::INFINITY, f64::min);
                let high = d.labels.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                if high <= low {
                    return Err("SDMFLOW_CONSTANT_RESPONSE".into());
                }
                if params.regression_loss == "mse" {
                    return Ok(Self::RegressionNet {
                        model: Network::fit(d, true, seed, params, true)?,
                        bounded: family == "relative",
                    });
                }
                for v in &mut temp.labels {
                    *v = (*v - low) / (high - low)
                }
                Ok(Self::ContinuousNet {
                    model: Network::train(&temp, true, seed, params)?,
                    low,
                    high,
                })
            }
            _ => Err(format!("SDMFLOW_UNSUPPORTED_REGRESSION: {algo}")),
        }
    }
}
