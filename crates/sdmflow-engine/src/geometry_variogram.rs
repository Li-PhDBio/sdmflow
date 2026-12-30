//! Pair-count-weighted spherical fits to binned classical empirical semivariograms.
//! These are exploration aids, not fitted-model validation or a guarantee of independence.
use super::Point;
use serde_json::{json, Value};

pub const MIN_SAMPLES: usize = 30;
pub const MIN_PAIRS: usize = 20;
pub const MIN_BINS: usize = 6;
pub const MAX_SAMPLES: usize = 1024;

#[derive(Clone)]
struct Bin {
    n: usize,
    distance: f64,
    gamma: Vec<f64>,
}

#[derive(Clone, Copy)]
struct Fit {
    range: f64,
    nugget: f64,
    partial: f64,
    error: f64,
}

fn spherical(h: f64, r: f64) -> f64 {
    let x = (h / r).min(1.);
    0.5 * x * (3. - x * x)
}

// At a fixed range, solve weighted regression with nonnegative nugget and sill.
fn trial(bins: &[&Bin], col: usize, range: f64) -> Option<Fit> {
    let (mut w, mut x, mut y, mut xx, mut xy) = (0., 0., 0., 0., 0.);
    for b in bins {
        let weight = b.n as f64;
        let s = spherical(b.distance, range);
        w += weight;
        x += weight * s;
        y += weight * b.gamma[col];
        xx += weight * s * s;
        xy += weight * s * b.gamma[col];
    }
    let var = xx - x * x / w;
    if var <= 1e-12 * w {
        return None;
    }
    let mut partial = (xy - x * y / w) / var;
    let mut nugget = (y - partial * x) / w;
    if nugget < 0. {
        nugget = 0.;
        partial = xy / xx;
    }
    if partial <= 0. || !partial.is_finite() || !nugget.is_finite() {
        return None;
    }
    let error = bins
        .iter()
        .map(|b| {
            let residual = b.gamma[col] - nugget - partial * spherical(b.distance, range);
            b.n as f64 * residual * residual
        })
        .sum::<f64>();
    error.is_finite().then_some(Fit {
        range,
        nugget,
        partial,
        error,
    })
}

fn fit(bins: &[&Bin], col: usize, lag: f64, scale: f64) -> Result<Value, &'static str> {
    if bins.len() < MIN_BINS {
        return Err("insufficient_bins");
    }
    let n = bins.iter().map(|b| b.n).sum::<usize>() as f64;
    let mean = bins.iter().map(|b| b.gamma[col] * b.n as f64).sum::<f64>() / n;
    let total = bins
        .iter()
        .map(|b| (b.gamma[col] - mean).powi(2) * b.n as f64)
        .sum::<f64>();
    if total <= n * 1e-20 {
        return Err("weak_structure");
    }
    let best = (1..=160)
        .filter_map(|step| trial(bins, col, lag * step as f64 / 160.))
        .min_by(|a, b| a.error.total_cmp(&b.error))
        .ok_or("weak_structure")?;
    let inside = bins.iter().filter(|b| b.distance < best.range).count();
    if inside < 2 || bins.len() - inside < 2 {
        return Err("range_unresolved");
    }
    let r2 = 1. - best.error / total;
    let sill = best.nugget + best.partial;
    if r2 < 0.35 || best.partial / sill < 0.15 {
        return Err("weak_structure");
    }
    if !(sill * scale).is_finite() {
        return Err("numeric_overflow");
    }
    Ok(
        json!({"status":"ok","range_km":best.range,"nugget":best.nugget*scale,
              "sill":sill*scale,"weighted_r2":r2,"structured_fraction":best.partial/sill}),
    )
}

fn diameter(points: &[Point]) -> f64 {
    let mut max: f64 = 0.;
    for (i, &a) in points.iter().enumerate() {
        for &b in &points[..i] {
            max = max.max(a.distance(b));
        }
    }
    max
}

fn bins(
    points: &[Point],
    rows: &[Vec<f64>],
    scales: &[f64],
    n: usize,
    lag: f64,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<Bin>, String> {
    let mut result = vec![
        Bin {
            n: 0,
            distance: 0.,
            gamma: vec![0.; scales.len()]
        };
        n
    ];
    for (i, &a) in points.iter().enumerate() {
        if cancelled() {
            return Err("SDMFLOW_CANCELLED".into());
        }
        for (j, &b) in points[..i].iter().enumerate() {
            let d = a.distance(b);
            if d <= 0. || d > lag {
                continue;
            }
            let k = ((d / lag * n as f64) as usize).min(n - 1);
            let bucket = &mut result[k];
            bucket.n += 1;
            bucket.distance += d;
            for (c, &scale) in scales.iter().enumerate() {
                if scale > 0. && scale.is_finite() {
                    bucket.gamma[c] += 0.5 * ((rows[i][c] - rows[j][c]) / scale).powi(2);
                }
            }
        }
    }
    for b in &mut result {
        if b.n == 0 {
            continue;
        }
        b.distance /= b.n as f64;
        for g in &mut b.gamma {
            *g /= b.n as f64;
        }
    }
    Ok(result)
}

/// Evaluate all continuous variables on the same deterministic sample, without a pair matrix.
pub fn estimate(
    names: &[String],
    points: &[Point],
    rows: &[Vec<f64>],
    count: usize,
    max_lag: Option<f64>,
    cancelled: impl Fn() -> bool,
) -> Result<Value, String> {
    if points.len() > MAX_SAMPLES
        || points.len() != rows.len()
        || names.is_empty()
        || names.len() > 24
        || !(6..=32).contains(&count)
        || max_lag.is_some_and(|v| !v.is_finite() || v <= 0. || v > 20038.)
        || rows
            .iter()
            .any(|r| r.len() != names.len() || r.iter().any(|x| !x.is_finite()))
    {
        return Err("SDMFLOW_RANGE_INPUT".into());
    }
    let span = diameter(points);
    let lag = max_lag.unwrap_or(0.5 * span);
    let scales: Vec<_> = (0..names.len())
        .map(|c| {
            let lo = rows.iter().map(|r| r[c]).fold(f64::INFINITY, f64::min);
            let hi = rows.iter().map(|r| r[c]).fold(f64::NEG_INFINITY, f64::max);
            hi - lo
        })
        .collect();
    let bins = bins(points, rows, &scales, count, lag, &cancelled)?;
    let pairs = bins.iter().map(|b| b.n).sum::<usize>();
    let supported: Vec<_> = bins.iter().filter(|b| b.n >= MIN_PAIRS).collect();
    let mut estimates = Vec::new();
    let mut ranges = Vec::new();
    for (c, name) in names.iter().enumerate() {
        let scale = scales[c].powi(2);
        let outcome = if rows.len() < MIN_SAMPLES {
            Err("insufficient_samples")
        } else if scales[c] == 0. {
            Err("constant")
        } else if !scale.is_finite() || scale == 0. {
            Err("numeric_overflow")
        } else {
            fit(&supported, c, lag, scale)
        };
        let mut r = match outcome {
            Ok(v) => {
                if let Some(km) = v["range_km"].as_f64() {
                    estimates.push(km);
                }
                v
            }
            Err(reason) => json!({"status":"unresolved","range_km":null,"reason":reason}),
        };
        r["variable"] = json!(name);
        r["sample_size"] = json!(points.len());
        r["pairs"] = json!(pairs);
        r["supported_bins"] = json!(supported.len());
        r["bins"] = Value::Array(
            bins.iter()
                .enumerate()
                .map(|(j, b)| {
                    json!({
                        "bin":j+1,"pairs":b.n,"distance_km":(b.n>0).then_some(b.distance),
                        "semivariance":(b.n>0 && scale.is_finite()).then_some(b.gamma[c]*scale)
                    })
                })
                .collect(),
        );
        ranges.push(r);
    }
    estimates.sort_by(f64::total_cmp);
    let suggested = (!estimates.is_empty()).then(|| crate::evaluation::quantile(&estimates, 0.5));
    Ok(
        json!({"ranges":ranges,"suggested_block_km":suggested,"valid_ranges":estimates.len(),
            "sample_size":points.len(),"diameter_km":span,"max_lag_km":lag,"bin_width_km":lag/count as f64,
            "method":"spherical_pair_weighted_semivariogram","distance_radius_km":super::DISTANCE_RADIUS_KM,
            "criteria":{"min_samples":MIN_SAMPLES,"min_pairs_per_bin":MIN_PAIRS,"min_supported_bins":MIN_BINS,
            "min_bins_each_side":2,"min_weighted_r2":0.35,"min_structured_fraction":0.15,"range_grid_steps":160}
        }),
    )
}
