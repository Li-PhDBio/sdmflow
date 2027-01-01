//! Numerical conventions of maxnet.default.regularization and glmnet's
//! binomial path. Applied only to the dedicated ENMeval adapter.
use super::solver::STEPS;

// R uses extended accumulators for summary statistics. Keep the low part
// through division to avoid changing the active set of collinear terms.
#[derive(Default)]
struct Sum {
    value: f64,
    residual: f64,
}

// Error-free decomposition of a finite sum into its high and low parts.
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let high = a + b;
    let delta = high - a;
    (high, (a - (high - delta)) + (b - delta))
}

impl Sum {
    fn add(&mut self, x: f64) {
        let (value, error) = two_sum(self.value, x);
        self.residual += error;
        self.value = value;
    }

    fn divided_by(self, n: f64) -> f64 {
        let q = self.value / n;
        q + ((-q).mul_add(n, self.value) + self.residual) / n
    }
}

fn deviation(col: &[f64], positive: &[usize]) -> f64 {
    let n = positive.len() as f64;
    let mut total = Sum::default();
    for &i in positive {
        total.add(col[i]);
    }
    let mean = total.divided_by(n);
    let mut squares = Sum::default();
    for &i in positive {
        let (d, error) = two_sum(col[i], -mean);
        let square = d * d;
        squares.add(square);
        squares.residual += d.mul_add(d, -square) + 2. * d * error;
    }
    squares.divided_by(n - 1.).sqrt()
}

pub(super) fn penalty(
    col: &[f64],
    positive: &[usize],
    span: f64,
    strength: f64,
    class: char,
) -> f64 {
    let n = positive.len() as f64;
    let sigma = if matches!(class, 'C' | 'T') {
        // These features are binary, so the variance follows from the count.
        let count = positive.iter().filter(|&&i| col[i] == 1.).count() as f64;
        if class == 'T' && (count == 0. || count == n) {
            return 1.;
        }
        (count * (n - count) / (n * (n - 1.))).sqrt()
    } else {
        deviation(col, positive)
    };
    let rate = match class {
        'C' if n <= 10. => 0.65 + (0.5 - 0.65) * (n / 10.),
        'C' => 0.5 - 0.25 * ((n - 10.) / 7.).min(1.),
        'T' => 2. - (n / 100.).min(1.),
        'H' => 0.5,
        _ => strength,
    };
    let mut cost = sigma * (rate / n.sqrt());
    if class == 'H' {
        cost = cost.max(sigma.max(1. / n.sqrt()) * 0.5 / n.sqrt());
    }
    cost.max(0.001 * span)
}

/// R builds the lambda sequence from sum(reg); glmnet then rescales penalty
/// factors to sum to the number of columns. The two sums use different precision.
pub(super) fn schedule(reg: &mut [f64], presences: usize, total: f64) -> [f64; STEPS] {
    let mut sum = Sum::default();
    for &v in reg.iter() {
        sum.add(v);
    }
    let p = reg.len() as f64;
    for v in reg.iter_mut() {
        *v = *v * p / sum.value;
    }
    let r_total = sum.value + sum.residual;
    let step = 4. / (STEPS - 1) as f64;
    std::array::from_fn(|i| {
        let exponent = if i + 1 == STEPS {
            0.
        } else {
            4. - i as f64 * step
        };
        10f64.powf(exponent) * r_total / p * presences as f64 / total
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn hinge_deviation_keeps_the_subtraction_residual() {
        // stats::sd((0:6)/6). One ULP in a penalty can activate a second
        // otherwise identical hinge during a full coordinate sweep.
        let column: Vec<_> = (0..=6).map(|i| i as f64 / 6.).collect();
        assert_eq!(
            super::deviation(&column, &[0, 1, 2, 3, 4, 5, 6]),
            0.3600411499115478
        );
    }
}
