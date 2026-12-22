use super::*;
use std::collections::HashMap;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spatial_selection_uses_real_zeros_or_the_response_median() {
        let mut rows = (0..8)
            .map(|i| Record {
                id: i,
                source: None,
                x: vec![i as f64],
                y: [0., 0., 0., 1., 1., 1., 2., 2.][i as usize],
                weight: 1.,
                fold: 0,
                lon: i as f64,
                lat: i as f64,
            })
            .collect::<Vec<_>>();
        let mut p = Project::default();
        p.folds = 2;
        p.cv = "strat_x".into();
        p.response = "abundance".into();
        p.balance = "presences".into();
        assign_folds(&p, &[], &mut rows).unwrap();
        assert_eq!(rows.iter().filter(|r| r.fold == 1).count(), 5);
        p.response = "ordinal".into();
        assign_folds(&p, &[], &mut rows).unwrap();
        assert_eq!(rows.iter().filter(|r| r.fold == 1).count(), 7);
        p.balance = "absence".into();
        assign_folds(&p, &[], &mut rows).unwrap();
        assert_eq!(rows.iter().filter(|r| r.fold == 1).count(), 3);
        p.balance = "all".into();
        assign_folds(&p, &[], &mut rows).unwrap();
        assert_eq!(rows.iter().filter(|r| r.fold == 1).count(), 4);
        p.response = "count".into();
        for row in &mut rows {
            row.y += 1.;
        }
        p.balance = "presences".into();
        assign_folds(&p, &[], &mut rows).unwrap();
        assert_eq!(rows.iter().filter(|r| r.fold == 1).count(), 7);
    }
    #[test]
    fn reference_spatial_partitions() {
        for count in 8..=13 {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../../validation/fixtures/partitions/partition{count}.csv"
            ));
            let mut rdr = csv::Reader::from_path(path).unwrap();
            let data = rdr
                .records()
                .map(|r| {
                    r.unwrap()
                        .iter()
                        .map(|v| v.parse::<f64>().unwrap())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            let mut rows = data
                .iter()
                .enumerate()
                .map(|(i, r)| Record {
                    id: i as u32,
                    source: Some(i + 2),
                    x: vec![r[3], r[4]],
                    y: r[2],
                    weight: 1.,
                    fold: 0,
                    lon: r[0],
                    lat: r[1],
                })
                .collect::<Vec<_>>();
            block(&mut rows, 0.).unwrap();
            for (i, row) in rows.iter().enumerate() {
                assert_eq!(row.fold, data[i][5] as usize, "block {count} row {i}")
            }
            for (axis, out) in [(0, 6), (1, 7), (2, 8)] {
                let value = |r: &Record| match axis {
                    0 => r.lon,
                    1 => r.lat,
                    _ => r.x[0],
                };
                let v = strata(&mut rows, 3, value, Some((0., true)), axis == 2).unwrap();
                for (i, row) in rows.iter().enumerate() {
                    let x = value(row);
                    if v.iter().all(|&q| (x - q).abs() > 1e-9)
                        && (axis != 2 || x >= v[0] && x <= v[3])
                    {
                        assert_eq!(
                            row.fold, data[i][out] as usize,
                            "axis {axis}, n {count}, row {i}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn strata_exclude_outside_gradient_without_reusing_test_as_training() {
        let mut r = (0..10)
            .map(|i| Record {
                id: i,
                source: None,
                x: vec![i as f64],
                y: f64::from((2..=7).contains(&i)),
                weight: 1.,
                fold: 0,
                lon: i as f64,
                lat: i as f64,
            })
            .collect::<Vec<_>>();
        strata(&mut r, 2, |s| s.x[0], Some((0., true)), true).unwrap();
        assert_eq!(
            r.iter().map(|v| v.fold).collect::<Vec<_>>(),
            [0, 0, 1, 1, 1, 2, 2, 2, 2, 0]
        );
    }
}

pub(super) fn axis(rows: &[Record]) -> fn(f64) -> f64 {
    let range = |convert: fn(f64) -> f64| {
        let values = rows.iter().map(|r| convert(r.lon));
        values.clone().fold(f64::NEG_INFINITY, f64::max) - values.fold(f64::INFINITY, f64::min)
    };
    let shift = |x: f64| x.rem_euclid(360.);
    if range(|x| x) > 180. && range(shift) < 180. {
        shift
    } else {
        |x| x
    }
}
// biomod2 turns factors into one-based ranks; category zero is not an absence.
pub(super) fn threshold(rows: &[Record], factor: bool) -> Result<f64> {
    if !factor && rows.iter().any(|row| row.y == 0.) {
        return Ok(0.);
    }
    if rows.is_empty() {
        return Err("SDMFLOW_EMPTY_SPATIAL_SAMPLE".into());
    }
    let mut y = rows.iter().map(|row| row.y).collect::<Vec<_>>();
    y.sort_by(f64::total_cmp);
    Ok(evaluation::quantile(&y, 0.5))
}

pub(super) fn block(rows: &mut [Record], threshold: f64) -> Result<()> {
    let lon = axis(rows);
    let mut locations = rows
        .iter()
        .filter(|r| r.y > threshold)
        .map(|r| (r.lat, lon(r.lon), r.id))
        .collect::<Vec<_>>();
    if locations.len() < 4 {
        return Err("SDMFLOW_BLOCK_SAMPLE: 空间分块至少需要四个高响应样本".into());
    }
    locations.sort_by(|a, b| a.0.total_cmp(&b.0));
    let halfway = locations.len().div_ceil(2);
    let mid = (locations[halfway - 1].0 + locations[halfway].0) * 0.5;
    let (down, up) = locations.split_at_mut(halfway);
    let mut assignment = HashMap::new();
    let mut cut = [0.; 2];
    for (side, group) in [down, up].into_iter().enumerate() {
        // The upper half reverses the entire sorted order, including
        // repeated coordinates from different observation periods.
        if side == 1 {
            group.reverse();
        }
        group.sort_by(|a, b| a.1.total_cmp(&b.1));
        let split = group.len().div_ceil(2);
        cut[side] = (group[split - 1].1 + group[split].1) * 0.5;
        for (i, point) in group.iter().enumerate() {
            assignment.insert(point.2, side * 2 + 1 + usize::from(i >= split));
        }
    }
    for r in rows {
        let upper = usize::from(r.lat > mid);
        let right = if upper == 0 {
            lon(r.lon) >= cut[0]
        } else {
            lon(r.lon) > cut[1]
        };
        r.fold = assignment
            .get(&r.id)
            .copied()
            .unwrap_or(2 * upper + 1 + usize::from(right));
    }
    Ok(())
}

pub(super) fn strata(
    rows: &mut [Record],
    k: usize,
    value: impl Fn(&Record) -> f64,
    balance: Option<(f64, bool)>,
    env: bool,
) -> Result<Vec<f64>> {
    let mut values = rows
        .iter()
        .filter(|r| balance.is_none_or(|(cut, high)| (r.y > cut) == high))
        .map(&value)
        .collect::<Vec<_>>();
    if values.len() < k || k < 2 {
        return Err("用于分层的样本少于折数".into());
    }
    values.sort_by(f64::total_cmp);
    let cuts = (0..=k)
        .map(|i| {
            // R quantile(type=7) skips arithmetic between identical values.
            // Rounding a repeated latitude up by one ULP changes the held fold.
            let q = (i as f64 * (100. / k as f64) / 100.).min(1.);
            let pos = 1. + (values.len() - 1) as f64 * q;
            let a = values[pos.floor() as usize - 1];
            let b = values[pos.ceil() as usize - 1];
            if a == b {
                a
            } else {
                let t = pos.fract();
                (1. - t) * a + t * b
            }
        })
        .collect::<Vec<_>>();
    for row in rows {
        let x = value(row);
        row.fold = if env && (x <= cuts[0] - 1. || x > cuts[k] + 1.) {
            0
        } else {
            1 + cuts[1..k].partition_point(|&v| if env { v < x } else { v <= x })
        };
    }
    Ok(cuts)
}
