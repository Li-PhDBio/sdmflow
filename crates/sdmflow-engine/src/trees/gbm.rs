use super::{
    logistic, poisson_deviance, quality, Criterion, Node, Rng, TrainingData, TreeOptions, Trees,
};

// gbm 2.1.8 每轮按原行序不放回抽样，抽满后仍消耗该轮其余随机数。
pub(super) fn sample(rng: &mut crate::sampling::Sampler, rows: &mut [usize], count: usize) {
    let mut picked = 0;
    for i in 0..rows.len() {
        let u = f64::from(rng.next_u32()).max(0.5) / 4294967296.;
        if u * ((rows.len() - i) as f64) < (count - picked) as f64 {
            rows[picked] = i;
            picked += 1;
        }
    }
    debug_assert_eq!(picked, count);
}

// For gradient boosting, interaction depth is a budget of splits. Grow
// the leaf with the largest improvement first, reusing ordered columns.
struct Tip {
    columns: Vec<Vec<usize>>,
    value: f64,
    best: Option<(f64, usize, f64)>,
    children: Option<(usize, usize)>,
}

fn tip(c: &Criterion, columns: Vec<Vec<usize>>) -> Tip {
    let ids = &columns[0];
    let sum: f64 = ids.iter().map(|&i| c.sum[i]).sum();
    let weight: f64 = ids.iter().map(|&i| c.mass[i]).sum();
    let denominator = match c.hessian {
        Some(h) => ids.iter().map(|&i| h[i]).sum(),
        None => weight,
    };
    let update = if denominator <= 1e-14 {
        0.
    } else {
        sum / denominator
    };
    let value = if c.log_link {
        (1. + update).max(1e-12).ln().clamp(-19., 19.)
    } else {
        update
    };
    let mut best = None;
    let mut improvement = 1e-12;
    if ids.len() / 2 >= c.min {
        for (feature, order) in columns.iter().enumerate() {
            let (mut a, mut w) = (0., 0.);
            for (j, pair) in order.windows(2).enumerate() {
                a += c.sum[pair[0]];
                w += c.mass[pair[0]];
                if j + 1 < c.min || order.len() - 1 - j < c.min || w <= 1e-12 || weight - w <= 1e-12
                {
                    continue;
                }
                let lo = c.x[pair[0]][feature];
                let hi = c.x[pair[1]][feature];
                if lo >= hi {
                    continue;
                }
                let gain =
                    quality(a, w, 0.) + quality(sum - a, weight - w, 0.) - quality(sum, weight, 0.);
                if gain > improvement {
                    improvement = gain;
                    best = Some((gain, feature, c.midpoint(lo, hi)));
                }
            }
        }
    }
    Tip {
        columns,
        value,
        best,
        children: None,
    }
}

fn assemble(tips: &[Tip], i: usize) -> Node {
    let t = &tips[i];
    match (t.children, t.best) {
        (Some((left, right)), Some((_, feature, threshold))) => Node::Split {
            feature,
            threshold,
            low: Box::new(assemble(tips, left)),
            high: Box::new(assemble(tips, right)),
        },
        _ => Node::Leaf(t.value),
    }
}

pub(super) fn grow(c: &Criterion, orders: &[Vec<usize>], sample: &[usize]) -> Node {
    let mut inside = vec![false; c.x.len()];
    for &i in sample {
        inside[i] = true;
    }
    let columns = orders
        .iter()
        .map(|order| order.iter().copied().filter(|&i| inside[i]).collect())
        .collect();
    let mut tips = vec![tip(c, columns)];
    for _ in 0..c.depth {
        let Some((id, (_, col, cut))) = tips
            .iter()
            .enumerate()
            .filter(|(_, t)| t.children.is_none())
            .filter_map(|(i, t)| t.best.map(|b| (i, b)))
            .max_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
        else {
            break;
        };
        let (left, right): (Vec<Vec<_>>, Vec<Vec<_>>) = std::mem::take(&mut tips[id].columns)
            .into_iter()
            .map(|v| v.into_iter().partition(|&i| c.x[i][col] <= cut))
            .unzip();
        tips[id].children = Some((tips.len(), tips.len() + 1));
        tips.push(tip(c, left));
        tips.push(tip(c, right));
    }
    assemble(&tips, 0)
}

// Scores every prefix of each inner fit on unseen rows. The caller only
// supplies the training portion of the outer split.
pub(super) fn select(
    d: &TrainingData,
    opt: &TreeOptions,
    seed: u64,
    numeric: bool,
    log_link: bool,
) -> Result<(usize, f64), String> {
    let k = opt.gbm_cv_folds;
    if d.labels.len() < k {
        return Err("SDMFLOW_GBM_INNER_SIZE".into());
    }
    let mut cfg = opt.clone();
    cfg.gbm_cv_folds = 0;
    let mut rng = Rng(seed.wrapping_add(0x62a1));
    let mut folds = vec![0; d.labels.len()];
    for cls in 0..if numeric { 1 } else { 2 } {
        let mut indices = d
            .labels
            .iter()
            .enumerate()
            .filter_map(|(i, &y)| (numeric || y == cls as f64).then_some(i))
            .collect::<Vec<_>>();
        if indices.len() < k {
            return Err("SDMFLOW_GBM_INNER_SIZE: 每类样本数不得少于内层折数".into());
        }
        rng.shuffle(&mut indices);
        for (j, i) in indices.into_iter().enumerate() {
            folds[i] = j % k;
        }
    }
    let mut scores = vec![0.; opt.trees];
    let mut mass = 0.;
    for fold in 0..k {
        let train: Vec<_> = (0..folds.len()).filter(|&i| folds[i] != fold).collect();
        let inner = TrainingData {
            features: train.iter().map(|&i| d.features[i].clone()).collect(),
            labels: train.iter().map(|&i| d.labels[i]).collect(),
            weights: d
                .weights
                .as_ref()
                .map(|w| train.iter().map(|&i| w[i]).collect()),
            variable_names: d.variable_names.clone(),
            fold_ids: None,
        };
        let model = Trees::fit(
            "GBM",
            &inner,
            &cfg,
            seed.wrapping_add(fold as u64 + 1),
            numeric,
            log_link,
        )?;
        for (i, &f) in folds.iter().enumerate() {
            if f != fold {
                continue;
            }
            let mut eta = model.base.unwrap_or(-60.);
            let y = d.labels[i];
            let w = d.weights.as_ref().map_or(1., |v| v[i]);
            mass += w;
            for (step, score) in scores.iter_mut().enumerate() {
                if let Some(tree) = model.forest.get(step) {
                    eta += opt.gbm_shrinkage * tree.value(&d.features[i]);
                }
                let loss = if log_link {
                    poisson_deviance(y, eta.clamp(-60., 60.).exp())
                } else if numeric {
                    (y - eta).powi(2)
                } else {
                    let p = logistic(eta).clamp(1e-15, 1. - 1e-15);
                    -2. * (y * p.ln() + (1. - y) * (-p).ln_1p())
                };
                *score += w * loss;
            }
        }
    }
    let (i, &loss) = scores
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .min_by(|a, b| a.1.total_cmp(b.1))
        .ok_or("SDMFLOW_GBM_CV_LOSS")?;
    Ok((i + 1, loss / mass))
}
