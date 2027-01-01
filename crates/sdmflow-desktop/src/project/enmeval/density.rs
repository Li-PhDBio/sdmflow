//! Bounded Gaussian kernel estimates for the training distribution.
//! Use all observations for usual tables, binned mass for very large inputs.
use super::*;

fn quantile(x: &[f64], p: f64) -> f64 {
    let i = p * (x.len() - 1) as f64;
    let j = i.floor() as usize;
    x[j] + i.fract() * (x[i.ceil() as usize] - x[j])
}
fn nrd0(x: &[f64]) -> f64 {
    let n = x.len() as f64;
    let mean = x.iter().sum::<f64>() / n;
    let sd = (x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.)).sqrt();
    let spread = (quantile(x, 0.75) - quantile(x, 0.25)) / 1.34;
    0.9 * if spread > 0. { sd.min(spread) } else { sd } * n.powf(-0.2)
}
fn mass(x: &[f64], lo: f64, hi: f64) -> Vec<(f64, usize)> {
    if x.len() <= 20000 {
        return x.iter().map(|&v| (v, 1)).collect();
    }
    let step = (hi - lo) / 4096.;
    let mut bins = vec![0; 4097];
    for &v in x {
        bins[(((v - lo) / step).round() as usize).min(4096)] += 1
    }
    bins.into_iter()
        .enumerate()
        .filter_map(|(i, n)| (n > 0).then_some((lo + i as f64 * step, n)))
        .collect()
}

pub(super) fn write(study: &Study) -> Result<()> {
    let mut f = csv::Writer::from_path(study.stage.join("environment_density.csv"))?;
    f.write_record([
        "variable",
        "role",
        "x",
        "density",
        "bandwidth",
        "n",
        "method",
    ])?;
    for (j, name) in study.names.iter().enumerate() {
        if study.categorical.contains(&j) {
            continue;
        }
        for (role, rows) in [
            ("occurrence", &study.occurrences),
            ("background", &study.background),
        ] {
            study.progress.check()?;
            let mut x = rows.iter().map(|r| r.x[j]).collect::<Vec<_>>();
            x.sort_unstable_by(f64::total_cmp);
            let (lo, hi) = (x[0], x[x.len() - 1]);
            let h = nrd0(&x);
            if !h.is_finite() || h <= 0. || lo == hi {
                f.serialize((name, role, lo, "", "", x.len(), "constant"))?;
                continue;
            }
            let values = mass(&x, lo, hi);
            let method = if x.len() > 20000 {
                "binned_gaussian_reflection"
            } else {
                "gaussian_reflection"
            };
            let norm = 1. / (x.len() as f64 * h * (2. * std::f64::consts::PI).sqrt());
            let kernel = |distance: f64| (-0.5 * (distance / h).powi(2)).exp();
            for i in 0..=128 {
                let u = lo + (hi - lo) * i as f64 / 128.;
                let density = values
                    .iter()
                    .map(|&(v, n)| {
                        let z = kernel(v - u)
                            + kernel((v - lo) + (u - lo))
                            + kernel((hi - v) + (hi - u));
                        n as f64 * z
                    })
                    .sum::<f64>()
                    * norm;
                f.serialize((name, role, u, density, h, x.len(), method))?;
            }
        }
    }
    f.flush()?;
    Ok(())
}
