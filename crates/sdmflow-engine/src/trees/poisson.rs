use super::{poisson_deviance, Criterion, Node, Rng, TreeOptions};

use crate::{outcomes::ClassTree, sampling::Sampler};

struct Branch {
    rate: f64,
    cost: f64,
    risk: f64,
    retained: usize,
    residual: f64,
    split: Option<(usize, f64, Box<[Branch; 2]>)>,
}
struct Data<'a> {
    x: &'a [Vec<f64>],
    y: &'a [f64],
    w: &'a [f64],
    classes: usize,
    probability: bool,
}
impl Data<'_> {
    fn mass(&self, ids: &[usize]) -> f64 {
        ids.iter().map(|&i| self.w[i]).sum()
    }
    fn events(&self, ids: &[usize]) -> f64 {
        ids.iter().map(|&i| self.w[i] * self.y[i]).sum()
    }
    fn loss(&self, y: f64, rate: f64) -> f64 {
        if self.probability {
            f64::from(y != f64::from(rate > 0.5))
        } else if self.classes > 0 {
            f64::from(y != rate)
        } else {
            poisson_deviance(y, rate)
        }
    }
    fn dev(&self, ids: &[usize], rate: f64) -> f64 {
        ids.iter()
            .map(|&i| self.w[i] * self.loss(self.y[i], rate))
            .sum()
    }
    fn branch(&self, tree: &Node, ids: &[usize], prior: f64, minimum: f64) -> Branch {
        let rate = if self.probability {
            self.events(ids) / self.mass(ids)
        } else if self.classes > 0 {
            let mut counts = vec![0.; self.classes];
            for &i in ids {
                counts[self.y[i] as usize] += self.w[i];
            }
            counts
                .iter()
                .enumerate()
                .rev()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap()
                .0 as f64
        } else {
            (1. + self.events(ids)) / (self.mass(ids) + prior)
        };
        let dev = self.dev(ids, rate);
        let mut node = Branch {
            rate,
            cost: 0.,
            risk: dev,
            retained: 0,
            residual: dev,
            split: None,
        };
        if dev <= minimum {
            return node;
        }
        if let Node::Split {
            feature,
            threshold,
            low,
            high,
        } = tree
        {
            let (a, b): (Vec<_>, Vec<_>) = ids
                .iter()
                .copied()
                .partition(|&i| self.x[i][*feature] <= *threshold);
            let l = self.branch(low, &a, prior, minimum);
            let r = self.branch(high, &b, prior, minimum);
            let mut count = 1 + l.retained + r.retained;
            let mut sum = l.residual + r.residual;
            let sequence = if l.cost < r.cost { [&l, &r] } else { [&r, &l] };
            // At a parent, use the cost of collapsing each whole child subtree.
            // A descendant collapsed for this comparison can still be predicted
            // at a smaller penalty. Its split limit cannot exceed the parent's.
            for branch in sequence {
                if branch.retained > 0 && (dev - sum) / count as f64 > branch.cost {
                    sum += branch.risk - branch.residual;
                    count -= branch.retained;
                }
            }
            let cost = (dev - sum) / count as f64;
            if cost > minimum {
                node.cost = cost;
                node.retained = count;
                node.residual = sum;
                node.split = Some((*feature, *threshold, Box::new([l, r])));
            }
        }
        node
    }
}
impl Branch {
    fn path(&self, upper: f64, penalties: &mut Vec<f64>) {
        if let Some((_, _, child)) = &self.split {
            let effective = upper.min(self.cost);
            penalties.push(effective);
            for c in child.iter() {
                c.path(effective, penalties)
            }
        }
    }
    fn at(&self, x: &[f64], penalty: f64) -> f64 {
        if self.cost > penalty {
            if let Some((feature, t, child)) = &self.split {
                return child[usize::from(x[*feature] > *t)].at(x, penalty);
            }
        }
        self.rate
    }
    fn materialize(self, penalty: f64) -> Node {
        if self.cost > penalty {
            if let Some((feature, threshold, children)) = self.split {
                let [lo, hi] = *children;
                return Node::Split {
                    feature,
                    threshold,
                    low: Box::new(lo.materialize(penalty)),
                    high: Box::new(hi.materialize(penalty)),
                };
            }
        }
        Node::Leaf(self.rate)
    }
}

pub(super) fn prune(
    tree: Node,
    criterion: &Criterion<'_>,
    y: &[f64],
    opt: &TreeOptions,
    seed: u64,
) -> Node {
    let data = Data {
        x: criterion.x,
        y,
        w: criterion.mass,
        classes: if criterion.poisson { 0 } else { 2 },
        probability: !criterion.poisson,
    };
    choose(tree, data, opt, seed, |rows| {
        criterion.fit(&mut Rng(seed), rows, 0)
    })
}

// Map an exclusive comparison to the adjacent inclusive floating-point bound.
fn into_node(tree: ClassTree) -> Node {
    match tree {
        ClassTree::Leaf(i) => Node::Leaf(i as f64),
        ClassTree::Split { j, cut, low, high } => Node::Split {
            feature: j,
            threshold: cut.next_down(),
            low: Box::new(into_node(*low)),
            high: Box::new(into_node(*high)),
        },
    }
}
fn into_class(tree: Node) -> ClassTree {
    match tree {
        Node::Leaf(i) => ClassTree::Leaf(i as usize),
        Node::Split {
            feature,
            threshold,
            low,
            high,
        } => ClassTree::Split {
            j: feature,
            cut: threshold.next_up(),
            low: Box::new(into_class(*low)),
            high: Box::new(into_class(*high)),
        },
    }
}
pub(crate) fn prune_class_tree(
    d: &crate::model_trait::TrainingData,
    classes: usize,
    w: &[f64],
    opt: &TreeOptions,
    seed: u64,
    grow: impl Fn(&[usize]) -> ClassTree,
) -> ClassTree {
    let data = Data {
        x: &d.features,
        y: &d.labels,
        w,
        classes,
        probability: false,
    };
    let tree = into_node(grow(&(0..d.labels.len()).collect::<Vec<_>>()));
    into_class(choose(tree, data, opt, seed, |ids| into_node(grow(ids))))
}

#[derive(Default, Clone)]
struct Risk {
    total: f64,
    squares: f64,
}
impl Risk {
    fn add(&mut self, error: f64, w: f64) {
        self.total += error * w;
        self.squares += error * error * w;
    }
    fn upper(&self, mass: f64) -> f64 {
        self.total
            + (self.squares - self.total * self.total / mass)
                .max(0.)
                .sqrt()
    }
}
fn best_split(errors: &[Risk], mass: f64) -> usize {
    // The first row is the unsplit root. Equal penalized scores favor the larger tree.
    let mut best = 1;
    for i in 2..errors.len() {
        if errors[i].upper(mass) <= errors[best].upper(mass) {
            best = i;
        }
    }
    best
}

fn choose(
    tree: Node,
    data: Data<'_>,
    opt: &TreeOptions,
    seed: u64,
    grow: impl Fn(&mut [usize]) -> Node,
) -> Node {
    let y = data.y;
    let all = (0..y.len()).collect::<Vec<_>>();
    let events = data.events(&all);
    if data.classes == 0 && events <= 0. {
        return Node::Leaf(0.);
    }
    let mass = data.mass(&all);
    let prior = if data.classes == 0 { mass / events } else { 0. };
    let risk = if data.classes == 0 {
        data.dev(&all, events / mass)
    } else {
        let mut counts = vec![0.; data.classes];
        for &i in &all {
            counts[y[i] as usize] += data.w[i];
        }
        mass - counts.into_iter().fold(0., f64::max)
    };
    let minimum = risk * opt.cta_cp;
    let base = data.branch(&tree, &all, prior, minimum);
    let mut penalties = Vec::new();
    base.path(f64::INFINITY, &mut penalties);
    penalties.sort_by(|a, b| b.total_cmp(a));
    penalties.dedup_by(|a, b| (*a - *b).abs() <= f64::EPSILON * risk);
    if opt.cta_xval < 2 || penalties.is_empty() || y.len() < opt.cta_xval {
        return base.materialize(minimum);
    }
    penalties.push(minimum);
    let folds = Sampler::new(seed).folds(y.len(), opt.cta_xval);
    let mut errors = vec![Risk::default(); penalties.len()];
    for k in 1..=opt.cta_xval {
        let (mut train, held): (Vec<_>, Vec<_>) = all.iter().copied().partition(|&i| folds[i] != k);
        let amount = data.events(&train);
        if data.classes == 0 && amount <= 0. {
            continue;
        }
        let tree = grow(&mut train);
        let weight = data.mass(&train);
        let trial = data.branch(
            &tree,
            &train,
            if data.classes == 0 {
                weight / amount
            } else {
                0.
            },
            minimum * weight / mass,
        );
        let mut upper = risk;
        for (error, &lower) in errors.iter_mut().zip(&penalties) {
            let cost = (upper * lower).sqrt() * weight / mass;
            for &i in &held {
                error.add(data.loss(y[i], trial.at(&data.x[i], cost)), data.w[i]);
            }
            upper = lower;
        }
    }
    let best = best_split(&errors, mass);
    base.materialize(penalties[best])
}

#[test]
fn selection_accounts_for_uncertainty_skips_the_stump_and_breaks_ties() {
    let mut safer = Risk::default();
    let mut riskier = Risk::default();
    for i in 0..100 {
        safer.add(0.4, 1.);
        riskier.add(if i == 0 { 37. } else { 0. }, 1.);
    }
    assert_eq!(
        best_split(&[Risk::default(), safer.clone(), riskier], 100.),
        1
    );
    assert_eq!(
        best_split(&[Risk::default(), safer.clone(), safer], 100.),
        2
    );
}
