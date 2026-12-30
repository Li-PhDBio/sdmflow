use sdmflow_engine::aoa::Aoa;
#[test]
fn local_density_matches_brute_force() {
    let rows: Vec<_> = (0..44)
        .map(|i| vec![i as f64 / 3., (i % 8) as f64])
        .collect();
    let m = Aoa::fit(&rows, None, None).unwrap();
    for pt in [vec![4., 4.], vec![0., 0.], vec![5.2, 3.1], vec![31., 9.]] {
        let expected = rows
            .iter()
            .filter(|x| {
                ((x[0] - pt[0]) / m.scales()[0]).hypot((x[1] - pt[1]) / m.scales()[1])
                    <= m.mean_distance() * m.threshold()
            })
            .count();
        assert_eq!(m.density(&pt).unwrap(), expected);
    }
}
#[test]
fn sampled_normalizer_uses_exact_fold_aware_neighbors() {
    let rows: Vec<_> = (0..12000).map(|i| vec![i as f64]).collect();
    let f: Vec<_> = (0..12000).map(|i| i / 3000 + 1).collect();
    let model = Aoa::fit_large(&rows, &f, None, 60000, 22, || false).unwrap();
    let a = model.mean_distance() * model.scales()[0];
    assert!((a - 4000.).abs() < 70.);
    assert!((model.training_di()[0].unwrap() * a - 3000.).abs() < 1e-7);
    assert!((model.training_di()[2999].unwrap() * a - 1.).abs() < 1e-7);
    assert!((model.predict(&[5000.25]).unwrap().di * a - 0.25).abs() < 1e-7);
    assert_eq!(
        model.mean_distance(),
        Aoa::fit_large(&rows, &f, None, 60000, 22, || false)
            .unwrap()
            .mean_distance()
    );
    assert!(Aoa::fit_large(&rows, &f, None, 60000, 22, || true)
        .unwrap_err()
        .contains("CANCELLED"))
}

#[test]
fn sampled_normalizer_supports_declared_limit_and_keeps_exact_queries() {
    use sdmflow_engine::aoa::{DensityBoundary, LARGE_MAX_ROWS};
    let n = LARGE_MAX_ROWS;
    let mut x: Vec<_> = (0..n).map(|i| vec![i as f64]).collect();
    let mut folds: Vec<_> = (0..n).map(|i| i % 5 + 1).collect();
    let fit = Aoa::fit_large(&x, &folds, None, 200_000, 171, || false).unwrap();
    let distance = fit.mean_distance() * fit.scales()[0];
    assert!((distance - (n as f64 + 1.) / 3.).abs() < 500.);
    for i in [0, n / 2, n - 1] {
        assert!((fit.training_di()[i].unwrap() * distance - 1.).abs() < 1e-7);
    }
    let q = [n as f64 / 2. + 0.3];
    let (pred, count) = fit
        .predict_with_boundary(&q, DensityBoundary::Strict)
        .unwrap();
    assert!((pred.di * distance - 0.3).abs() < 1e-7);
    assert_eq!(count, 2);
    assert_eq!(fit.density(&q).unwrap(), 2);
    x.push(vec![n as f64]);
    folds.push(1);
    assert!(Aoa::fit_large(&x, &folds, None, 200_000, 171, || false).is_err());
}
