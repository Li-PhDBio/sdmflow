//! Weighted numeric feature ranks for the CPU histogram split strategy.
//! Boundaries are chosen from observed float32 values, then stored as
//! float64 upper limits for the native <= tree predicate.
#[derive(Clone, Copy)]
struct Rank {
    value: f32,
    before: f32,
    after: f32,
}

fn thin(points: Vec<Rank>, limit: usize) -> Vec<Rank> {
    if points.len() <= limit {
        return points;
    }
    let mut result = Vec::with_capacity(limit);
    let first = points[0].after;
    let end = points.last().unwrap().before;
    result.push(points[0]);
    // Choose the observation whose weighted rank interval is closest to
    // each interior quantile. Ties at shared boundaries go to the right.
    let boundaries: Vec<f32> = points
        .windows(2)
        .map(|pair| 0.5 * (pair[0].after + pair[1].before))
        .collect();
    for i in 1..limit - 1 {
        let target = first + (end - first) * i as f32 / (limit - 1) as f32;
        let j = boundaries.partition_point(|&b| b <= target);
        if points[j].value != result.last().unwrap().value {
            result.push(points[j]);
        }
    }
    if result.last().unwrap().value != points.last().unwrap().value {
        result.push(*points.last().unwrap());
    }
    result
}

pub(super) fn cuts(x: &[Vec<f64>], weights: &[f64], ncol: usize) -> Result<Vec<Vec<f64>>, String> {
    let mut columns = Vec::with_capacity(ncol);
    for col in 0..ncol {
        let mut pairs = x
            .iter()
            .zip(weights)
            .map(|(r, &w)| (r[col] as f32, w as f32))
            .collect::<Vec<_>>();
        pairs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut summary = Vec::<Rank>::new();
        let mut total = 0f32;
        for (value, w) in pairs {
            if !value.is_finite() || !(total + w).is_finite() || w <= 0. {
                return Err("SDMFLOW_HISTOGRAM_RANGE".into());
            }
            if let Some(row) = summary.last_mut().filter(|r| r.value == value) {
                row.after += w;
            } else {
                summary.push(Rank {
                    value,
                    before: total,
                    after: total + w,
                });
            }
            total += w;
        }
        let mut level = 1;
        while (2048 * level + 1) * (1usize << level) < x.len() {
            level += 1;
        }
        let coarse = thin(summary, 2048 * level + 1);
        let pruned = thin(thin(coarse, 2048), 257);
        let mut bounds = Vec::new();
        for rank in pruned.iter().skip(1).take(255) {
            let hi = rank.value;
            let mid = 0.5 * (hi as f64 + hi.next_down() as f64);
            bounds.push(if hi.to_bits() & 1 == 0 {
                mid.next_down()
            } else {
                mid
            });
        }
        columns.push(bounds);
    }
    Ok(columns)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observed_boundaries_keep_ties_and_are_limited_to_256_bins() {
        let a = (0..3000)
            .map(|i| vec![(i % 3) as f64, i as f64])
            .collect::<Vec<_>>();
        let b = cuts(&a, &vec![1.; a.len()], 2).unwrap();
        assert_eq!((b[0].len(), b[1].len()), (2, 255));
        for i in 0..3 {
            assert_eq!(b[0].partition_point(|&v| v < i as f64), i);
        }
        assert!(b[1].windows(2).all(|w| w[0] < w[1]));
    }
}
