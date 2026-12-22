use sdmflow_engine::background::{level_sample, plan, BackgroundRng, NearestPresence};
#[test]
fn weighted_geographic_sample_and_stream_match_terra() {
    let candidates = (1u32..=100)
        .filter(|i| ![4, 6, 9, 25, 27, 45, 47, 64, 66, 79, 82, 85, 98].contains(i))
        .map(|i| i - 1)
        .collect::<Vec<_>>();
    let mut rng = BackgroundRng::new(42).unwrap();
    let mut ids = rng.raster(candidates.clone(), 10, 10., 1., 10).unwrap();
    ids.sort();
    assert_eq!(ids, [7, 10, 17, 29, 32, 33, 38, 53, 72, 85]);
    let mut ids = rng.raster(candidates.clone(), 10, 10., 1., 12).unwrap();
    ids.sort();
    assert_eq!(ids, [1, 21, 25, 38, 39, 48, 58, 61, 64, 74, 87, 91]);
    let mut ids = rng.raster(candidates, 10, 10., 1., 8).unwrap();
    ids.sort();
    assert_eq!(ids, [15, 27, 35, 48, 49, 56, 62, 93]);
    assert_eq!(plan(&[120, 80, 120, 70]), vec![0, 2, 1, 3]);
}

#[test]
fn table_points_use_uniform_r_sampling() {
    let mut rng = BackgroundRng::new(42).unwrap();
    let rows = (1u32..=100)
        .filter(|i| ![4, 6, 9, 25, 27, 45, 47, 64, 66, 79, 82, 85, 98].contains(i))
        .collect::<Vec<_>>();
    let mut got = rng.points(rows.clone(), 10).unwrap();
    got.sort();
    assert_eq!(got, [21, 29, 30, 42, 54, 56, 74, 81, 86, 100]);
    let mut got = rng.points(rows, 12).unwrap();
    got.sort();
    assert_eq!(got, [3, 7, 23, 29, 31, 32, 39, 41, 48, 49, 67, 97]);
}

#[test]
fn priority_and_covered_levels_are_sampled_once() {
    let a = [1, 1, 2, 2, 3, 3, 4, 4];
    let b = [4, 3, 3, 3, 1, 1, 1, 4];
    let masks = [
        vec![false, false, false, true, true, true, false, false],
        vec![false, false, true, false, false, false, false, true],
    ];
    let seen = [true, true, false, false, false, false, false, false];
    let cols = vec![a.to_vec(), b.to_vec()];
    for (out, priority, expected) in [
        (&[false; 8], false, vec![0, 2, 4, 6, 5, 7]),
        (&seen, false, vec![2, 4, 6]),
        (&[false; 8], true, vec![3, 4, 7, 0]),
        (&seen, true, vec![3, 4, 7]),
    ] {
        let result = level_sample(
            &cols,
            out,
            if priority { &masks[..] } else { &[] },
            &mut BackgroundRng::new(42).unwrap(),
        )
        .unwrap();
        assert_eq!(result, expected);
    }
    assert!(level_sample(&cols, &seen[..3], &[], &mut BackgroundRng::new(42).unwrap()).is_err());
}

#[test]
fn distance_matches_geographic_reference_and_crosses_dateline() {
    let tree = NearestPresence::new(&[(0.5, 9.5)]).unwrap();
    assert!((tree.km(1.5, 9.5) - 109.79277297790).abs() < 1e-8);
    assert!((tree.km(0.5, 8.5) - 111.31949079327).abs() < 1e-8);
    assert!((tree.km(1.5, 8.5) - 156.46234705664).abs() < 1e-8);
    let tree = NearestPresence::new(&[(179.5, 0.), (0., 0.)]).unwrap();
    assert!((tree.km(-179.5, 0.) - 111.31949079327).abs() < 1e-8);
    assert!(NearestPresence::new(&[]).is_err());
}
