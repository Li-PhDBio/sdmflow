//! 单位球上按弦长建立候选网格，最终仍按原始大圆距离和输入顺序判定。
use super::*;
use std::collections::HashMap;
pub(super) fn filter(
    rows: impl Iterator<Item = Record>,
    distance: f64,
    dropped: &mut Vec<(usize, &'static str)>,
    progress: &Progress,
) -> Result<Vec<Record>> {
    let mut kept = Vec::<Record>::new();
    if distance <= 0. {
        progress.check()?;
        return Ok(rows.collect());
    }
    progress.step("按最小距离稀疏样本")?;
    let cell = (2.
        * (distance / 12742.0176)
            .min(std::f64::consts::FRAC_PI_2)
            .sin()
        + 1e-14)
        .max(1e-10);
    let mut buckets = HashMap::<(u64, i64, i64, i64), Vec<usize>>::new();
    'next: for (i, row) in rows.enumerate() {
        if i % 128 == 0 {
            progress.check()?;
        }
        let (sy, cy) = row.lat.to_radians().sin_cos();
        let (sx, cx) = row.lon.to_radians().sin_cos();
        let bin = |v: f64| (v / cell).floor() as i64;
        let (x, y, z) = (bin(cy * cx), bin(cy * sx), bin(sy));
        let kind = if row.y == 0. { 0 } else { row.y.to_bits() };
        for a in x - 1..=x + 1 {
            for b in y - 1..=y + 1 {
                for c in z - 1..=z + 1 {
                    if let Some(ids) = buckets.get(&(kind, a, b, c)) {
                        for (j, &id) in ids.iter().enumerate() {
                            if j % 256 == 0 {
                                progress.check()?;
                            }
                            if great_circle(row.lon, row.lat, &kept[id]) < distance {
                                dropped.push((row.source.unwrap_or(0), "distance"));
                                continue 'next;
                            }
                        }
                    }
                }
            }
        }
        buckets.entry((kind, x, y, z)).or_default().push(kept.len());
        kept.push(row);
    }
    progress.check()?;
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_brute_force_at_poles_and_dateline() {
        let mut values = vec![
            (179.999, 1.),
            (-179.999, 1.),
            (123., 89.999),
            (2., 89.999),
            (0., 0.),
            (0., 0.),
        ];
        for i in 0..500 {
            values.push((
                ((i * 37) % 360) as f64 - 180.,
                ((i * 71) % 180) as f64 - 90.,
            ));
        }
        let rows = values
            .into_iter()
            .enumerate()
            .map(|(i, (lon, lat))| Record {
                id: i as u32,
                source: Some(i + 2),
                lon,
                lat,
                y: if i < 5 { 1. } else { (i % 3) as f64 },
                x: vec![],
                fold: 0,
                weight: 1.,
            })
            .collect::<Vec<_>>();
        for d in [0.0001, 1., 100., 2300., 20040.] {
            let mut expected = vec![];
            for r in &rows {
                if !expected
                    .iter()
                    .any(|b: &&Record| r.y == b.y && great_circle(r.lon, r.lat, b) < d)
                {
                    expected.push(r);
                }
            }
            let got = filter(rows.iter().cloned(), d, &mut vec![], &Progress::default()).unwrap();
            assert_eq!(
                got.iter().map(|r| r.id).collect::<Vec<_>>(),
                expected.iter().map(|r| r.id).collect::<Vec<_>>()
            );
        }
        let progress = Progress::default();
        progress.cancel();
        assert!(filter(rows.into_iter(), 1., &mut vec![], &progress).is_err());
    }
}
