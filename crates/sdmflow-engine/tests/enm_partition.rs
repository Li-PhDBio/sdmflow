use sdmflow_engine::enm_partition::{partition, Bioclim, Point};

fn point(presence: bool, lon: f64, lat: f64) -> Point {
    Point {
        presence,
        lon,
        lat,
        cell: None,
        group: None,
    }
}

fn occurrences() -> Vec<Point> {
    let x = [4, 0, 3, 1, 2, 3, 1, 0, 4, 2, 3];
    let y = [0, 0, 1, 2, 2, 3, 3, 4, 4, 1, 0];
    x.into_iter()
        .zip(y)
        .map(|(x, y)| point(true, x as f64, y as f64))
        .collect()
}

#[test]
fn four_block_orientations_keep_ties_and_midpoints_in_reference_order() {
    let mut rows = occurrences();
    rows.extend((0..9).map(|j| point(false, j as f64 / 2., j as f64 / 2.)));
    // ENMeval 2.0.6 get.block with an odd number of presences and ties on each axis.
    for (axis, expected, bg) in [
        (
            "lat_lon",
            [2, 1, 2, 1, 3, 4, 3, 3, 4, 1, 2],
            [1, 1, 1, 1, 1, 3, 4, 4, 4],
        ),
        (
            "lon_lat",
            [3, 1, 3, 1, 2, 4, 2, 2, 4, 1, 3],
            [1, 1, 1, 1, 2, 2, 4, 4, 4],
        ),
        (
            "lat_lat",
            [1, 1, 2, 2, 3, 3, 3, 4, 4, 2, 1],
            [1, 1, 2, 2, 2, 3, 3, 4, 4],
        ),
        (
            "lon_lon",
            [4, 1, 3, 1, 2, 3, 2, 1, 4, 2, 3],
            [1, 1, 1, 2, 2, 2, 3, 4, 4],
        ),
    ] {
        let groups = partition("block", &rows, axis, &[], 0, 42).unwrap();
        assert_eq!(groups.folds, [1, 2, 3, 4]);
        assert_eq!(&groups.groups[..11], expected, "{axis}");
        assert_eq!(&groups.groups[11..], bg, "{axis}");
    }
}

#[test]
fn random_and_jackknife_hold_out_occurrences_only() {
    let mut rows = occurrences();
    rows.insert(1, point(false, 50., 20.));
    rows.push(point(false, 60., 30.));
    // predicts 0.2-2 folds, R Mersenne-Twister.
    for (seed, expected) in [
        (42, [3, 1, 4, 2, 2, 4, 4, 3, 2, 1, 1]),
        (314, [1, 2, 2, 3, 1, 2, 4, 3, 4, 4, 1]),
        (2718, [1, 4, 2, 3, 4, 1, 1, 3, 2, 4, 2]),
    ] {
        let p = partition("randomkfold", &rows, "", &[], 4, seed).unwrap();
        assert_eq!(p.folds, [1, 2, 3, 4]);
        assert_eq!((p.groups[1], p.groups[12]), (0, 0));
        assert_eq!(
            p.groups.into_iter().filter(|&g| g > 0).collect::<Vec<_>>(),
            expected
        );
    }
    let p = partition("jackknife", &rows, "", &[], 0, 0).unwrap();
    assert_eq!(p.groups, [1, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0]);
    assert_eq!(p.folds.len(), 11);
    for mode in ["none", "testing"] {
        let p = partition(mode, &rows, "", &[], 0, 0).unwrap();
        assert!(p.folds.is_empty());
        assert_eq!(p.groups, vec![0; rows.len()]);
    }
}

#[test]
fn checkerboards_aggregate_from_the_northwest_in_two_steps() {
    // First row of ENMeval's 7 x 11 raster, including a partial eastern tile.
    let rows: Vec<_> = (0..11)
        .map(|col| Point {
            cell: Some((0, col)),
            ..point(col % 2 == 0, col as f64 + 0.5, 6.5)
        })
        .collect();
    let first = partition("checkerboard1", &rows, "", &[2], 0, 0).unwrap();
    assert_eq!(first.groups, [1, 1, 2, 2, 1, 1, 2, 2, 1, 1, 2]);
    let both = partition("checkerboard2", &rows, "", &[2, 2], 0, 0).unwrap();
    assert_eq!(both.groups, [1, 1, 3, 3, 2, 2, 4, 4, 1, 1, 3]);
    assert_eq!(
        partition("checkerboard", &rows, "", &[2, 2], 0, 0)
            .unwrap()
            .groups,
        both.groups
    );
    for f in [&[][..], &[2, 0], &[1, 2, 3]] {
        assert!(partition("checkerboard", &rows, "", f, 0, 0).is_err());
    }
    assert!(partition("checkerboard", &rows, "", &[40], 0, 0).is_err());
    let mut missing = rows;
    missing[3].cell = None;
    assert!(partition("checkerboard1", &missing, "", &[2], 0, 0).is_err());
}

#[test]
fn user_preserves_shared_background_and_rejects_invalid_groups() {
    let mut rows = occurrences();
    rows.push(point(false, 20., 30.));
    for (i, row) in rows.iter_mut().enumerate() {
        row.group = Some(if row.presence { 1 + i % 3 } else { 0 });
    }
    let x = partition("user", &rows, "", &[], 0, 0).unwrap();
    assert_eq!(x.folds, [1, 2, 3]);
    assert_eq!(x.groups, [1, 2, 3, 1, 2, 3, 1, 2, 3, 1, 2, 0]);
    for bad in [None, Some(0), Some(10000)] {
        rows[0].group = bad;
        assert!(partition("user", &rows, "", &[], 0, 0).is_err());
    }
    assert!(partition("randomkfold", &rows, "", &[], 12, 0).is_err());
    assert!(partition("block", &rows, "east", &[], 0, 0).is_err());
    assert!(partition("block", &rows[..3], "lon_lon", &[], 0, 0).is_err());
}

#[test]
fn bioclim_matches_midrank_ties_constants_and_directional_tails() {
    let a = [1., 1., 1., 3., 6., 8., 9., 9.];
    let c = [0., 1., 2., 3., 4., 5., 5., 5.];
    let train: Vec<_> = a.into_iter().zip(c).map(|(x, y)| [x, 5., y]).collect();
    let refs: Vec<_> = train.iter().map(|r| r.as_slice()).collect();
    let m = Bioclim::fit(&refs).unwrap();
    assert_eq!(m.n_features(), 3);
    let reloaded: Bioclim = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
    for (value, both, low, high, mixed) in [
        (-0.5, 0., 0., 1., 0.),
        (1., 0.375, 0.375, 1., 0.375),
        (3., 0.75, 0.75, 1., 0.875),
        (8., 0.625, 0.75, 0.625, 1.),
        (9., 0.25, 0.75, 0.25, 1.),
        (15., 0., 0.75, 0., 1.),
    ] {
        let x = [value, 5., 2.5];
        assert_eq!(m.predict(&x), both);
        assert_eq!(m.predict_tails(&x, &[-1]).unwrap(), low);
        assert_eq!(m.predict_tails(&x, &[1]).unwrap(), high);
        assert_eq!(reloaded.predict_tails(&x, &[-1, 0, 1]).unwrap(), mixed);
    }
    assert_eq!(m.predict(&[5., 4., 2.5]), 0.);
    assert_eq!(m.predict_tails(&[5., 5., 2.5], &[]).unwrap(), 0.75);
    assert!(m.predict_tails(&[5., 5., 2.5], &[2]).is_err());
    assert!(m.predict_tails(&[5., 5., 2.5], &[0, -1]).is_err());
    assert!(m.predict(&[f64::NAN, 5., 1.]).is_nan());
    assert!(m.predict(&[1.]).is_nan());
    assert!(Bioclim::fit(&[&[1.]]).is_err());
    assert!(Bioclim::fit(&[&[1.][..], &[2., 3.][..]]).is_err());
}
