//! Degree-one adaptive spline search. A new predictor enters as a pair of
//! hinges, spanning a linear term and a kink. Later knots add just one slope.
use super::{design, dot, orthogonal, Result, Term};
use nalgebra::DMatrix;

#[derive(Clone, Copy)]
struct Grid {
    span: usize,
    edge: usize,
    start: usize,
    fda: bool,
}
impl Grid {
    fn new(n: usize, p: usize, fda: bool) -> Self {
        // Friedman spacing for the intercept parent; all rows are in support.
        let span = ((((n * p) as f64 / -0.95f64.ln()).log2() / 2.5).floor() as usize).max(1);
        let edge = ((3.0 + (20. * p as f64).log2()) as usize)
            .min((n / 2).saturating_sub(1))
            .max(1);
        let avail = n.saturating_sub(2 * edge);
        let odd = if avail <= span {
            avail
        } else if avail.is_multiple_of(span) {
            span
        } else {
            avail % span
        };
        Self {
            span,
            edge,
            start: edge + odd / 2,
            fda,
        }
    }
    // A fixed rank stride can land inside the same tied block for every
    // proposed knot. If it excludes the entire axis, use distinct boundaries.
    fn on_axis(mut self, ids: &[usize], x: &[Vec<f64>], j: usize) -> Self {
        if self.fda
            && !(self.edge..=ids.len() - self.edge).any(|i| {
                i.is_multiple_of(self.span) && i > 1 && x[ids[i - 1]][j] != x[ids[i - 2]][j]
            })
        {
            self.span = 1;
        }
        self
    }
    fn test(&self, above: usize, ordinal: usize, steps: usize, distinct: bool) -> bool {
        if self.fda {
            ordinal >= self.edge
                && above >= self.edge
                && ordinal.is_multiple_of(self.span)
                && distinct
        } else {
            ordinal > self.edge
                && steps >= self.start
                && (steps - self.start).is_multiple_of(self.span)
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Candidate {
    predictor: usize,
    cut: Option<f64>,
    pair: bool,
    gain: f64,
}
impl Candidate {
    fn terms(self) -> Vec<Term> {
        let j = self.predictor;
        match self.cut {
            None => vec![Term::Linear(j)],
            Some(x) if self.pair => vec![Term::Hinge(j, x, 1.), Term::Hinge(j, x, -1.)],
            Some(x) => vec![Term::Hinge(j, x, 1.)],
        }
    }
}

struct Search<'a> {
    x: &'a [Vec<f64>],
    roots: Vec<f64>,
    order: Vec<Vec<usize>>,
    grid: Grid,
    q: Vec<Vec<f64>>,
    residual: Vec<f64>,
    used: Vec<bool>,
}
impl Search<'_> {
    fn include(&mut self, t: &Term) -> bool {
        let col = self
            .x
            .iter()
            .zip(&self.roots)
            .map(|(row, w)| w * t.value(row))
            .collect();
        let Some(q) = orthogonal(col, &self.q) else {
            return false;
        };
        let projection = dot(&q, &self.residual);
        for (e, v) in self.residual.iter_mut().zip(&q) {
            *e -= v * projection;
        }
        self.q.push(q);
        true
    }
    fn candidate(&self, j: usize, step: usize, ceiling: f64) -> Candidate {
        let linear = if self.used[j] {
            None
        } else {
            let col = self
                .x
                .iter()
                .zip(&self.roots)
                .map(|(r, w)| r[j] * w)
                .collect();
            orthogonal(col, &self.q)
        };
        let base = linear.as_ref().map_or(0., |q| dot(q, &self.residual));
        let gain = base * base;
        let mut best = Candidate {
            predictor: j,
            cut: None,
            pair: linear.is_some(),
            gain,
        };
        let ids = &self.order[j];
        let grid = self.grid.on_axis(ids, self.x, j);
        let mut tmp = vec![[0.; 2]; self.q.len() + usize::from(best.pair)];
        let mut steps = 0;
        let (mut w0, mut w1, mut w2) = (0., 0., 0.);
        let (mut e0, mut e1) = (0., 0.);
        let tol = if !self.grid.fda && step * 2 + 1 + usize::from(best.pair) >= 15 {
            1e-5
        } else {
            0.01
        };
        // Descending suffix sums give every admissible knot's exact weighted
        // reduction without constructing an n-by-n candidate matrix.
        for i in (1..ids.len()).rev() {
            let id = ids[i];
            let v = self.x[id][j];
            let k = self.x[ids[i - 1]][j];
            let root = self.roots[id];
            let w = root * root;
            w0 += w;
            w1 += w * v;
            w2 += w * v * v;
            let e = root * (self.residual[id] - linear.as_ref().map_or(0., |q| q[id] * base));
            e0 += e;
            e1 += e * v;
            for (c, q) in tmp.iter_mut().zip(self.q.iter().chain(&linear)) {
                let z = q[id] * root;
                c[0] += z;
                c[1] += z * v;
            }
            if v > k || steps > 0 {
                steps += 1;
            }
            let distinct = i == 1 || k != self.x[ids[i - 2]][j];
            if !grid.test(ids.len() - i, i, steps, distinct) {
                continue;
            }
            let squared = |a: &[f64; 2]| (a[1] - k * a[0]).powi(2);
            let centered = w2 - 2. * k * w1 + k * k * w0 - squared(&tmp[0]);
            let variance = centered - tmp[1..].iter().map(squared).sum::<f64>();
            if variance <= tol * centered || variance <= 1e-14 {
                continue;
            }
            let delta = gain + (e1 - k * e0).powi(2) / variance;
            if delta > best.gain && delta < ceiling {
                best.cut = Some(k);
                best.gain = delta;
            }
        }
        best
    }
}
pub(super) fn fit(
    x: &[Vec<f64>],
    y: &[f64],
    weights: &[f64],
    fda: bool,
    penalty: f64,
) -> Result<Vec<Term>> {
    let (n, p) = (x.len(), x[0].len());
    let steps = p.clamp(10, 24);
    if n.saturating_mul(p + 2 * steps + 6) > 15_000_000 {
        return Err("SDMFLOW_SPLINE_MEMORY".into());
    }
    let roots: Vec<_> = weights.iter().map(|v| v.sqrt()).collect();
    let order = (0..p)
        .map(|j| {
            let mut ids: Vec<_> = (0..n).collect();
            ids.sort_unstable_by(|&a, &b| x[a][j].total_cmp(&x[b][j]));
            ids
        })
        .collect();
    let mut state = Search {
        x,
        order,
        grid: Grid::new(n, p, fda),
        q: Vec::new(),
        used: vec![false; p],
        residual: y.iter().zip(&roots).map(|(y, w)| y * w).collect(),
        roots,
    };
    if !state.include(&Term::Constant) {
        return Err("SDMFLOW_NO_WEIGHT".into());
    }
    let mut terms = vec![Term::Constant];
    let initial = dot(&state.residual, &state.residual);
    let mut previous = initial;
    for step in 0..steps {
        let rss = dot(&state.residual, &state.residual);
        if rss <= initial * 0.001 || terms.len() >= n.saturating_sub(1) {
            break;
        }
        let ceiling = (rss * 1.01).min(previous * if fda { 2. } else { 10. });
        let mut best = Candidate::default();
        for j in 0..p {
            let next = state.candidate(j, step, ceiling);
            if next.gain > best.gain {
                best = next;
            }
        }
        if best.gain <= 0.001 * if fda { rss } else { initial } {
            break;
        }
        let before = terms.len();
        for term in best.terms() {
            if state.include(&term) {
                terms.push(term);
            }
        }
        if before == terms.len() {
            break;
        }
        previous = best.gain;
        state.used[best.predictor] = true;
    }
    drop(state);
    let response = DMatrix::from_column_slice(n, 1, y);
    // Each knot contributes two slopes when it introduces a predictor.
    prune(x, &response, weights, terms, penalty * 0.5, !fda)
}

// For weighted least squares, the squared coordinates of L^-1 X'Wy
// are the successive reductions in RSS, with L the factor of X'WX.
// This lets us evaluate every prefix considered by backward subset search
// without refitting the whole training matrix for each term and each prefix.
pub(super) fn prune(
    x: &[Vec<f64>],
    y: &DMatrix<f64>,
    w: &[f64],
    terms: Vec<Term>,
    penalty: f64,
    prefixes: bool,
) -> Result<Vec<Term>> {
    let n = x.len();
    let a = design(x, &terms);
    let mut wa = a.clone();
    for mut col in wa.column_iter_mut() {
        for (v, &weight) in col.iter_mut().zip(w) {
            *v *= weight;
        }
    }
    let gram = wa.tr_mul(&a);
    let rhs = wa.tr_mul(y);
    let total = y
        .row_iter()
        .zip(w)
        .map(|(row, w)| row.norm_squared() * w)
        .sum::<f64>();
    let mut active: Vec<_> = (0..terms.len()).collect();
    let mut chosen = active.clone();
    let mut lowest = f64::INFINITY;
    loop {
        let m = active.len();
        let g = gram.select_rows(&active).select_columns(&active);
        let factor = g.cholesky().ok_or("SDMFLOW_MARS_SINGULAR")?;
        let b = rhs.select_rows(&active);
        let z = factor
            .l()
            .solve_lower_triangular(&b)
            .ok_or("SDMFLOW_MARS_SINGULAR")?;
        let mut rss = total;
        for (i, row) in z.row_iter().enumerate() {
            rss -= row.norm_squared();
            if !prefixes && i + 1 < m {
                continue;
            }
            let cost = ((i + 1) as f64 + penalty * i as f64) / n as f64;
            if cost >= 1. {
                continue;
            }
            let score = rss.max(0.) / (1. - cost).powi(2);
            if score < lowest {
                lowest = score;
                chosen = active[..=i].to_vec();
            }
        }
        if m == 1 {
            break;
        }
        let beta = factor.solve(&b);
        let inv = factor.inverse();
        let cost = |j| beta.row(j).norm_squared() / inv[(j, j)];
        let remove = (1..m).min_by(|&u, &v| cost(u).total_cmp(&cost(v))).unwrap();
        active.remove(remove);
    }
    Ok(chosen.into_iter().map(|j| terms[j].clone()).collect())
}
