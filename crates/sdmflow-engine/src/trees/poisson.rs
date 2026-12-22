use super::{poisson_deviance, Criterion, Node, Rng, TreeOptions};

// R-compatible permutation for the internal rpart cross-validation only.
// Outer validation samples never enter this calculation.
struct Sampler {
    mt: [u32; 624],
    pos: usize,
}
impl Sampler {
    fn new(seed: u64) -> Self {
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
    fn next16(&mut self) -> usize {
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
        (v >> 16) as usize
    }
    fn folds(&mut self, n: usize, k: usize) -> Vec<usize> {
        let mut indices = (0..n).map(|i| i % k + 1).collect::<Vec<_>>();
        (1..=n)
            .rev()
            .map(|len| {
                let bits = usize::BITS - (len - 1).leading_zeros();
                let mask = usize::MAX.checked_shr(usize::BITS - bits).unwrap_or(0);
                loop {
                    let mut index = 0;
                    for _ in 0..=bits / 16 {
                        index = (index << 16) | self.next16()
                    }
                    index &= mask;
                    if index < len {
                        break indices.swap_remove(index);
                    }
                }
            })
            .collect()
    }
}

struct Branch {
    rate: f64,
    cost: f64,
    split: Option<(usize, f64, Box<[Branch; 2]>)>,
}
struct Data<'a> {
    x: &'a [Vec<f64>],
    y: &'a [f64],
    w: &'a [f64],
}
impl Data<'_> {
    fn mass(&self, ids: &[usize]) -> f64 {
        ids.iter().map(|&i| self.w[i]).sum()
    }
    fn events(&self, ids: &[usize]) -> f64 {
        ids.iter().map(|&i| self.w[i] * self.y[i]).sum()
    }
    fn dev(&self, ids: &[usize], rate: f64) -> f64 {
        ids.iter()
            .map(|&i| self.w[i] * poisson_deviance(self.y[i], rate))
            .sum()
    }
    fn branch(&self, tree: &Node, ids: &[usize], prior: f64) -> (Branch, f64, Vec<(f64, usize)>) {
        let rate = (1. + self.events(ids)) / (self.mass(ids) + prior);
        let dev = self.dev(ids, rate);
        let mut node = Branch {
            rate,
            cost: 0.,
            split: None,
        };
        let mut path = Vec::new();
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
            let (l, dl, mut left) = self.branch(low, &a, prior);
            let (r, dr, right) = self.branch(high, &b, prior);
            left.extend(right);
            left.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            // Pool any descendant with a greater marginal risk reduction than its parent.
            let mut reduction = dev - dl - dr;
            let mut count = 1;
            while let Some(&(gain, n)) = left.last() {
                if gain < reduction / count as f64 {
                    break;
                }
                left.pop();
                count += n;
                reduction += gain * n as f64;
            }
            node.cost = reduction / count as f64;
            node.split = Some((*feature, *threshold, Box::new([l, r])));
            left.push((node.cost, count));
            path = left;
        }
        (node, dev, path)
    }
}
impl Branch {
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
    };
    let all = (0..y.len()).collect::<Vec<_>>();
    let events = data.events(&all);
    if events <= 0. {
        return Node::Leaf(0.);
    }
    let mass = data.mass(&all);
    let (base, risk, path) = data.branch(&tree, &all, mass / events);
    let minimum = risk * opt.cta_cp;
    let mut penalties = path
        .into_iter()
        .rev()
        .map(|v| v.0)
        .filter(|&x| x > minimum)
        .collect::<Vec<_>>();
    penalties.dedup_by(|a, b| (*a - *b).abs() <= f64::EPSILON * risk);
    if opt.cta_xval < 2 || penalties.is_empty() || y.len() < opt.cta_xval {
        return base.materialize(minimum);
    }
    penalties.push(minimum);
    let folds = Sampler::new(seed).folds(y.len(), opt.cta_xval);
    let mut errors = vec![0.; penalties.len()];
    for k in 1..=opt.cta_xval {
        let (mut train, held): (Vec<_>, Vec<_>) = all.iter().copied().partition(|&i| folds[i] != k);
        let amount = data.events(&train);
        if amount <= 0. {
            continue;
        }
        let tree = criterion.fit(&mut Rng(seed), &mut train, 0);
        let weight = data.mass(&train);
        let (trial, _, _) = data.branch(&tree, &train, weight / amount);
        let mut upper = risk;
        for (error, &lower) in errors.iter_mut().zip(&penalties) {
            let cost = (upper * lower).sqrt() * weight / mass;
            for &i in &held {
                *error += data.w[i] * poisson_deviance(y[i], trial.at(&data.x[i], cost));
            }
            upper = lower;
        }
    }
    let best = errors
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .unwrap()
        .0;
    base.materialize(penalties[best])
}

#[cfg(test)]
mod tests {
    use super::*;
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
