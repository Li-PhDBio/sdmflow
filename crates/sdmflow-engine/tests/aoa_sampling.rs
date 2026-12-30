use sdmflow_engine::aoa::Aoa;

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-10, "{a} != {b}")
}

#[test]
fn sampled_changes_only_the_normalizer_not_the_nearest_neighbors_or_support() {
    let rows = (0..86)
        .map(|i| vec![(i % 7) as f64, (i * i % 113) as f64, (i % 5) as f64])
        .collect::<Vec<_>>();
    let folds = (0..86).map(|i| i % 6).collect::<Vec<_>>();
    let weights = Some(&[0.5, 1.1, 0.0][..]);
    let exact = Aoa::fit(&rows, Some(&folds), weights).unwrap();
    let sampled = Aoa::fit_large(&rows, &folds, weights, 40_000, 192, || false).unwrap();
    assert_eq!(sampled.normalization().sample_size, 40_000);
    assert_eq!(sampled.normalization().seed, Some(192));
    assert!(sampled.normalization().standard_error > 0.);
    assert_eq!(exact.normalization().standard_error, 0.);
    near(sampled.radius(), exact.radius());
    for (i, &fold) in folds.iter().enumerate() {
        let d1 = exact.training_di()[i];
        let d2 = sampled.training_di()[i];
        if fold == 0 {
            assert_eq!((d1, d2), (None, None));
            continue;
        }
        near(
            d1.unwrap() * exact.mean_distance(),
            d2.unwrap() * sampled.mean_distance(),
        );
    }
    for point in [vec![2.7, 5.0, 1.0], vec![8., 50., 0.], vec![-0.2, 3., 9.]] {
        let a = exact.predict(&point).unwrap();
        let (b, count) = sampled.predict_with_density(&point).unwrap();
        near(a.di * exact.mean_distance(), b.di * sampled.mean_distance());
        assert_eq!(a.inside, b.inside);
        assert_eq!(count, sampled.density(&point).unwrap());
        assert_eq!(count, exact.density(&point).unwrap());
    }
}

#[test]
fn dense_repeated_points_are_counted_individually_including_the_boundary() {
    let rows = vec![vec![0.], vec![1.], vec![2.]];
    let fit = Aoa::fit(&rows, None, None).unwrap();
    assert_eq!(fit.density(&[1.]).unwrap(), 3);
    assert_eq!(fit.density(&[3.]).unwrap(), 1);
    assert_eq!(fit.density(&[3.001]).unwrap(), 0);
    let repeated: Vec<_> = (0..120).map(|i| vec![(i % 3) as f64]).collect();
    let fold: Vec<_> = (0..120).map(|i| i % 4 + 1).collect();
    let fit = Aoa::fit_large(&repeated, &fold, None, 10_000, 42, || false).unwrap();
    near(fit.threshold(), 0.);
    assert_eq!(fit.density(&[1.]).unwrap(), 40);
    assert_eq!(fit.density(&[1.1]).unwrap(), 0);
}

#[test]
fn invalid_sample_budgets_and_same_fold_only_inputs_fail_explicitly() {
    let rows = vec![vec![0.], vec![1.], vec![2.]];
    for budget in [1, 9999, 2_000_001] {
        assert!(
            Aoa::fit_large(&rows, &[1, 2, 1], None, budget, 42, || false)
                .unwrap_err()
                .starts_with("SDMFLOW_AOA_PAIR_SAMPLE")
        );
    }
    assert!(
        Aoa::fit_large(&rows, &[1, 1, 1], None, 10_000, 42, || false)
            .unwrap_err()
            .starts_with("SDMFLOW_AOA_FOLDS")
    );
    let fallback = Aoa::fit_large(&rows, &[1, 2, 1], None, 0, 42, || false).unwrap();
    assert_eq!(fallback.normalization().seed, None);
}
