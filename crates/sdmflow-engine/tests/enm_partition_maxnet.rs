use sdmflow_engine::model_trait::TrainingData;
fn fixture(factors: bool) -> TrainingData {
    let mut features = Vec::new();
    let mut labels = Vec::new();
    for i in 0..120 {
        let mut row = vec![
            ((i * 17 % 137) as f64 - 60.) / 8.,
            ((i * 47 % 131) as f64 - 65.) / 8.,
            ((i * 31 % 127) as f64 - 50.) / 8.,
        ];
        let level = [2., 7., 42., 101.][i % 4];
        labels.push(f64::from(
            (row[0] > 1. && row[1] < 4.5 && level != 7.) || i % 19 == 0,
        ));
        if factors {
            row.push(level);
        }
        features.push(row);
    }
    let variable_names = (0..if factors { 4 } else { 3 })
        .map(|j| format!("v{j}"))
        .collect();
    TrainingData {
        features,
        labels,
        weights: None,
        fold_ids: None,
        variable_names,
    }
}
use sdmflow_engine::enm_partition::MaximumEntropy;

#[test]
fn maxnet_paths_match_r_outputs_for_thresholds_factors_and_augmented_background() {
    // maxnet 0.1.4, glmnet 4.1-3. Two clamping modes and all response scales.
    for (fc, rm, cat, add, n, link, extrapolated, logistic, cloglog) in [
        (
            "T",
            0.75,
            false,
            true,
            3,
            -5.85133442938,
            -5.85133442938,
            0.17311768947,
            0.1888983923,
        ),
        (
            "LQHPT",
            0.5,
            false,
            true,
            18,
            -3.51723897412,
            -3.68213041335,
            0.65734531242,
            0.85315680468,
        ),
        (
            "LQHPT",
            0.5,
            true,
            true,
            27,
            -3.12024918746,
            -3.40694258523,
            0.72890436933,
            0.93203315165,
        ),
        (
            "T",
            1.5,
            true,
            false,
            4,
            -4.04841011312,
            -4.04841011312,
            0.51276395404,
            0.65089875819,
        ),
    ] {
        let data = fixture(cat);
        let columns: &[usize] = if cat { &[3] } else { &[] };
        let model = MaximumEntropy::train_enm(&data, fc, rm, columns, add).unwrap();
        let loaded: MaximumEntropy =
            serde_json::from_slice(&serde_json::to_vec(&model).unwrap()).unwrap();
        let row = &[-20., 1., -3., 101.][..data.n_features()];
        assert_eq!(model.ncoef_enm(), n, "{fc} {cat}");
        assert_eq!(model.coefficients_enm().len(), n);
        for (out, clamp, expected) in [
            ("link", true, link),
            ("link", false, extrapolated),
            ("raw", true, f64::exp(link)),
            ("exponential", true, f64::exp(link)),
            ("logistic", true, logistic),
            ("cloglog", true, cloglog),
        ] {
            let y = loaded.predict_enm(row, out, clamp).unwrap();
            assert!(
                (y - expected).abs() < 1e-7,
                "{fc} {cat} {out} {clamp}: {y} vs {expected}"
            );
        }
    }
}

#[test]
fn invalid_profiles_weights_and_unknown_factor_levels_do_not_fall_back() {
    let mut data = fixture(true);
    for bad in ["", "LQPH", "LHHT", "lq", "LX"] {
        assert!(MaximumEntropy::train_enm(&data, bad, 1., &[3], true).is_err());
    }
    for m in [0., -1., f64::INFINITY, f64::from_bits(1), f64::MAX] {
        assert!(MaximumEntropy::train_enm(&data, "L", m, &[3], true).is_err());
    }
    let model = MaximumEntropy::train_enm(&data, "LQ", 1., &[3], true).unwrap();
    assert!(model.predict_enm(&[0., 1., 1., 4.], "raw", true).is_err());
    assert!(model.predict_enm(&data.features[0], "bad", false).is_err());
    data.weights = Some((0..120).map(|i| if i == 0 { 0.5 } else { 1. }).collect());
    assert!(MaximumEntropy::train_enm(&data, "L", 1., &[3], true).is_err());
}

#[test]
fn duplicate_threshold_columns_predict_both_sides_of_r_named_knots() {
    // maxnet 0.1.4 with glmnet 4.1-3. The two cuts have identical indicator
    // columns at training points, but separate new rows between the cuts.
    let d = fixture(false);
    let model = MaximumEntropy::train_enm(&d, "QPT", 0.75, &[], false).unwrap();
    assert_eq!(model.ncoef_enm(), 7);
    for (x, expected) in [
        (3., -4.464553908978725),
        (3.25, 2.45321132298357),
        (3. + 1. / 6., -4.460962162898703),
        (3.16666666666667, 2.4511322164788547),
        (3.499999999, 2.4605815763236576),
        (3.5, 3.4920584683466744),
        (4., 3.5118971774572945),
    ] {
        let actual = model.predict_enm(&[x, 3., 2.], "link", true).unwrap();
        assert!(
            (expected - actual).abs() < 1e-7,
            "x={x}, expected {expected}, got {actual}"
        );
    }
}
