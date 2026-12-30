use sdmflow_engine::aoa::{Aoa, MAX_ROWS};

fn near(got: f64, expected: f64) {
    assert!((got - expected).abs() < 1e-9, "{got} expected {expected}");
}

#[test]
fn five_fold_cast_reference_distinguishes_unsupported_combinations() {
    // Frozen CAST 1.1.2 fixture: L2, no weighting, interleaved five-fold validation.
    let rows: Vec<_> = (0..100)
        .map(|i| {
            let u = -1. + 2. * i as f64 / 99.;
            vec![u, u + 0.03 * ((i + 1) as f64).cos()]
        })
        .collect();
    let folds: Vec<_> = (0..100).map(|i| 1 + i % 5).collect();
    let model = Aoa::fit(&rows, Some(&folds), None).unwrap();
    near(model.threshold(), 0.05158088177244911);
    for (query, expected, inside) in [
        ([0., 0.], 0.02220448414649365, true),
        ([0.8, -0.8], 1.1560978347715172, false),
        ([1.2, 1.2], 0.2754587721827447, false),
        ([0.35, 0.35], 0.01776188218832649, true),
    ] {
        let prediction = model.predict(&query).unwrap();
        near(prediction.di, expected);
        assert_eq!(prediction.inside, inside);
    }
    for point in &rows {
        near(model.predict(point).unwrap().di, 0.);
    }
}

#[test]
fn mean_distance_ignores_diagonal_and_training_di_excludes_entire_held_group() {
    // Distances in the original units are 1, 4, 5, 3, 4, 1; their mean is 3.
    let rows = vec![vec![0.], vec![1.], vec![4.], vec![5.]];
    let single = Aoa::fit(&rows, None, None).unwrap();
    near(single.threshold(), 1. / 3.);
    near(single.means()[0], 2.5);
    near(single.scales()[0], (17_f64 / 3.).sqrt());
    near(single.mean_distance(), 3. / single.scales()[0]);
    let grouped = Aoa::fit(&rows, Some(&[1, 1, 2, 2]), None).unwrap();
    near(grouped.threshold(), 4. / 3.);
    for (di, expected) in grouped.training_di().iter().zip([4., 3., 3., 4.]) {
        near(di.unwrap(), expected / 3.);
    }
    assert!(grouped.predict(&[8.9]).unwrap().inside);
    assert!(!single.predict(&[9.]).unwrap().inside);
}

#[test]
fn training_only_rows_are_neighbors_but_not_threshold_observations() {
    let rows = vec![vec![0.], vec![1.], vec![4.], vec![5.]];
    let model = Aoa::fit(&rows, Some(&[1, 0, 2, 2]), None).unwrap();
    assert_eq!(model.training_di()[1], None);
    near(model.training_di()[0].unwrap(), 1. / 3.);
    near(model.training_di()[2].unwrap(), 1.);
}

#[test]
fn weights_and_zero_weight_constant_columns_are_explicit() {
    let rows = vec![vec![0., 1.], vec![1., 1.], vec![2., 1.]];
    let model = Aoa::fit(&rows, None, Some(&[2., 0.])).unwrap();
    assert_eq!(model.weights(), &[2., 0.]);
    near(model.mean_distance(), 8. / 3.);
    near(model.predict(&[1.5, 10.]).unwrap().di, 0.375);
    assert!(model.predict(&[1., f64::NAN]).is_err());
    assert!(model.predict(&[1.]).is_err());
    assert!(Aoa::fit(&rows, None, None).is_err());
    assert!(Aoa::fit(&rows, None, Some(&[0., 0.])).is_err());
    assert!(Aoa::fit(&rows, None, Some(&[-1., 0.])).is_err());
}

#[test]
fn invalid_reference_sets_fail_with_specific_codes() {
    let rows = vec![vec![0.], vec![1.], vec![2.]];
    for (folds, code) in [
        (vec![1, 1, 1], "SDMFLOW_AOA_FOLDS"),
        (vec![0, 0, 0], "SDMFLOW_AOA_FOLDS"),
        (vec![1, 2], "SDMFLOW_AOA_FOLDS"),
    ] {
        assert!(Aoa::fit(&rows, Some(&folds), None)
            .unwrap_err()
            .starts_with(code));
    }
    let input = vec![vec![0.]; MAX_ROWS + 1];
    assert!(Aoa::fit(&input, None, None)
        .unwrap_err()
        .starts_with("SDMFLOW_AOA_SIZE"));
    assert!(Aoa::fit(&[vec![1.], vec![1., 2.]], None, None).is_err());
    assert!(Aoa::fit(&[vec![1.], vec![f64::NAN]], None, None).is_err());
}

#[test]
fn explicit_outliers_do_not_inflate_limit_and_cancellation_exits_early() {
    let mut rows: Vec<Vec<_>> = (0..7).map(|i| vec![i as f64]).collect();
    rows.push(vec![100.]);
    let m = Aoa::fit(&rows, None, None).unwrap();
    near(m.threshold(), 1. / (m.scales()[0] * m.mean_distance()));
    assert!(!m.predict(&[50.]).unwrap().inside);
    let err = Aoa::fit_with_cancel(&rows, None, None, || true).unwrap_err();
    assert!(err.starts_with("SDMFLOW_CANCELLED"));
}
