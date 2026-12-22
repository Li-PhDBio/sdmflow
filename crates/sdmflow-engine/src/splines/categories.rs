use super::*;

// Select a single additive spline basis for all indicator responses.
// Prefix moments evaluate each candidate kink without forming an n-by-n matrix.
pub(super) fn basis(data: &TrainingData, classes: usize, penalty: f64) -> Result<Vec<Term>> {
    let n = data.n_samples();
    let p = data.n_features();
    if n.saturating_mul(p + classes + 32) > 15_000_000 {
        return Err("SDMFLOW_SPLINE_MEMORY".into());
    }
    let scale = Standard::learn(&data.features)?;
    let x = data
        .features
        .iter()
        .map(|r| scale.transform(r))
        .collect::<Vec<_>>();
    let w = data.weights.clone().unwrap_or_else(|| vec![1.; n]);
    let root = w.iter().map(|a| a.sqrt()).collect::<Vec<_>>();
    let y = DMatrix::from_fn(n, classes, |i, j| f64::from(data.labels[i] == j as f64));
    let mut terms = vec![Term::Constant];
    let mut q = vec![orthogonal(root.clone(), &[]).ok_or("SDMFLOW_NO_WEIGHT")?];
    let mut residual = DMatrix::from_fn(n, classes, |i, j| y[(i, j)] * root[i]);
    fn remove(res: &mut DMatrix<f64>, basis: &[f64]) -> f64 {
        let mut gain = 0.;
        for mut column in res.column_iter_mut() {
            let v = dot(column.as_slice(), basis);
            gain += v * v;
            for (x, b) in column.iter_mut().zip(basis) {
                *x -= v * b;
            }
        }
        gain
    }
    remove(&mut residual, &q[0]);
    let initial = residual.norm_squared();
    let mut linear = vec![false; p];
    let orders = (0..p)
        .map(|j| {
            let mut ids = (0..n).collect::<Vec<_>>();
            ids.sort_unstable_by(|&i, &k| x[k][j].total_cmp(&x[i][j]));
            ids
        })
        .collect::<Vec<_>>();
    let endspan = (7.min(n / 4)).max(1);
    let cap = (2 * p + 1).clamp(21, 32).min(n.saturating_sub(1));
    while terms.len() < cap {
        let mut best = 0.;
        let mut choice = None;
        for j in 0..p {
            let line = if linear[j] {
                None
            } else {
                orthogonal((0..n).map(|i| x[i][j] * root[i]).collect(), &q)
            };
            let mut work = residual.clone();
            let mut base = 0.;
            if let Some(col) = &line {
                base = remove(&mut work, col);
                if base > best {
                    best = base;
                    choice = Some((j, None));
                }
            }
            if terms.len() + 1 + usize::from(line.is_some()) > cap {
                continue;
            }
            let mut cov0 = vec![0.; q.len() + 1];
            let mut cov1 = cov0.clone();
            let mut yt0 = vec![0.; classes];
            let mut yt1 = yt0.clone();
            let (mut s0, mut s1, mut s2) = (0., 0., 0.);
            let ids = &orders[j];
            for (i, pair) in ids.windows(2).enumerate() {
                let id = pair[0];
                let v = x[id][j];
                s0 += w[id];
                s1 += w[id] * v;
                s2 += w[id] * v * v;
                for (h, col) in q.iter().chain(line.iter()).enumerate() {
                    let z = col[id] * root[id];
                    cov0[h] += z;
                    cov1[h] += z * v;
                }
                for h in 0..classes {
                    let z = work[(id, h)] * root[id];
                    yt0[h] += z;
                    yt1[h] += z * v;
                }
                let knot = x[pair[1]][j];
                if v <= knot || i + 1 < endspan || n - i - 1 < endspan {
                    continue;
                }
                let norm = s2 - 2. * knot * s1 + s0 * knot * knot;
                let projected = cov1
                    .iter()
                    .zip(&cov0)
                    .map(|(a, b)| (a - b * knot).powi(2))
                    .sum::<f64>();
                let variance = norm - projected;
                if variance <= 1e-9 * norm.max(1.) {
                    continue;
                }
                let gain = base
                    + yt1
                        .iter()
                        .zip(&yt0)
                        .map(|(a, b)| (a - b * knot).powi(2))
                        .sum::<f64>()
                        / variance;
                if gain > best + 1e-9 {
                    best = gain;
                    choice = Some((j, Some(knot)));
                }
            }
        }
        let Some((j, knot)) = choice else { break };
        if best < initial * 1e-3 {
            break;
        }
        let add = match knot {
            None => vec![Term::Linear(j)],
            Some(k) if linear[j] => vec![Term::Hinge(j, k, 1.)],
            Some(k) => vec![Term::Hinge(j, k, 1.), Term::Hinge(j, k, -1.)],
        };
        let before = terms.len();
        for t in add {
            let values = x.iter().zip(&root).map(|(r, w)| w * t.value(r)).collect();
            if let Some(col) = orthogonal(values, &q) {
                remove(&mut residual, &col);
                q.push(col);
                terms.push(t);
            }
        }
        linear[j] = true;
        if before == terms.len() {
            break;
        }
    }

    let mut chosen = terms.clone();
    let mut lowest = f64::INFINITY;
    loop {
        let m = terms.len();
        let a = design(&x, &terms);
        let mut wa = a.clone();
        for mut col in wa.column_iter_mut() {
            for (v, weight) in col.iter_mut().zip(&w) {
                *v *= weight;
            }
        }
        let gram = wa.tr_mul(&a) + DMatrix::<f64>::identity(m, m) * 1e-10;
        let inv = gram.try_inverse().ok_or("SDMFLOW_MARS_SINGULAR")?;
        let beta = &inv * wa.tr_mul(&y);
        let residual = &y - a * &beta;
        let rss = residual
            .row_iter()
            .zip(&w)
            .map(|(row, w)| row.norm_squared() * w)
            .sum::<f64>();
        let df = m as f64 + penalty * (m - 1) as f64;
        if df < n as f64 {
            let score = rss / (1. - df / n as f64).powi(2);
            if score < lowest {
                lowest = score;
                chosen = terms.clone();
            }
        }
        if m == 1 {
            break;
        }
        let cost = |j| beta.row(j).norm_squared() / inv[(j, j)];
        let remove = (1..m).min_by(|&a, &b| cost(a).total_cmp(&cost(b))).unwrap();
        terms.remove(remove);
    }
    Ok(chosen)
}
