use sdmflow_engine::evaluation::*;
use std::collections::BTreeMap;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../../validation/fixtures/", $name, ".csv"))
    };
}
fn rows(text: &str) -> Vec<Vec<f64>> {
    text.lines()
        .skip(1)
        .map(|l| l.split(',').map(|s| s.parse().unwrap()).collect())
        .collect()
}
fn check(expected: &str, got: &BTreeMap<String, Option<f64>>) {
    for row in expected.lines().skip(1) {
        let (key, v) = row.split_once(',').unwrap();
        let key = key.trim_matches('"');
        if v == "NA" {
            assert!(got[key].is_none());
            continue;
        }
        let value: f64 = v.parse().unwrap();
        assert!(
            (value - got[key].unwrap()).abs() < 1e-8,
            "{key} expected {value} got {:?}",
            got[key]
        );
    }
}
#[test]
fn binary_metrics_and_thresholds() {
    let data = rows(fixture!("threshold"));
    let labels: Vec<_> = data.iter().map(|row| row[0]).collect();
    let scores: Vec<_> = data.iter().map(|row| row[1]).collect();
    for r in &data {
        assert_eq!(threshold(r[1], 0.5, false), r[2]);
        assert_eq!(threshold(r[1], 0.5, true), r[3]);
    }
    let metrics = binary(&labels, &scores, 0.5).unwrap();
    check(fixture!("binary"), &metrics.biomod);
    assert!((metrics.raw["POFD"].unwrap() - 0.3).abs() < 1e-12);
    assert!((metrics.mpa_cutoff - 0.405).abs() < 1e-12);
    let optimum = optimal_tss(&labels, &scores, 100).unwrap();
    let refrow = fixture!("optimum")
        .lines()
        .nth(1)
        .unwrap()
        .split(',')
        .skip(1)
        .map(|s| s.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    assert!((optimum.0 - refrow[0]).abs() < 0.0005);
    assert!((optimum.1 - refrow[3]).abs() < 1e-8);
}
#[test]
fn nonbinary_metrics() {
    let measured = numeric(
        &[3., 1., 2., 5., 4., 7., 8.],
        &[2.2, 1., 2.7, 4.7, 4.3, 6.5, 7.9],
        2,
    )
    .unwrap();
    check(fixture!("numeric"), &measured);
    check(
        fixture!("classes"),
        &classes(
            &[0, 0, 1, 1, 1, 2, 2, 2, 2],
            &[0, 2, 1, 1, 0, 2, 2, 1, 1],
            3,
        )
        .unwrap(),
    );
    check(
        fixture!("unbalanced"),
        &classes(
            &[0, 0, 0, 0, 0, 0, 1, 1, 1, 2],
            &[0, 0, 0, 1, 1, 2, 0, 1, 2, 0],
            3,
        )
        .unwrap(),
    );
}
#[test]
fn range_size() {
    let mut r = Range::default();
    for t in rows(fixture!("change")) {
        assert_eq!(r.observe(t[0] > 0., t[1] > 0.), t[2] as i8);
    }
    let source = fixture!("range");
    for (key, value) in source
        .lines()
        .next()
        .unwrap()
        .split(',')
        .zip(&rows(source)[0])
    {
        assert_eq!(r.report()[key.trim_matches('"')], Some(*value));
    }
    assert_eq!(Range::default().report()["PercGain"], None);
}
#[test]
fn invalid_scores_are_rejected() {
    assert!(binary(&[0., 0.], &[0., 0.], 0.5).is_err());
    assert!(binary(&[1., 0.], &[0.], 0.5).is_err());
    assert!(binary(&[1., 0.], &[f64::NAN, 0.], 0.5).is_err());
    assert!(binary(&[1., 0.], &[1.5, 0.], 0.5).is_err());
    assert!(numeric(&[], &[], 1).is_err());
    assert!(classes(&[0, 1], &[1, 99], 2).is_err());
    assert!(optimal_tss(&[1., 0.], &[0.7, 0.3], 1).is_err());
}

#[test]
fn envelope_with_r_quantiles() {
    use sdmflow_engine::models::Envelope;
    let v = rows(fixture!("sre"));
    let x: Vec<_> = v.iter().filter(|r| r[2] == 1.).map(|r| &r[..2]).collect();
    let envelope = Envelope::new(&x, 0.1).unwrap();
    for row in &v {
        assert_eq!(envelope.predict(&row[..2]), row[3])
    }
    assert!(Envelope::new(&x, 0.5).is_err());
}

#[test]
fn binary_ensemble_rules() {
    use sdmflow_engine::ensemble::*;
    let p = [0.1, 0.8, 0.3];
    let w = [1., 2., 1.];
    let cut = [0.2, 0.4, 0.25];
    let result = combine(&p, &w, &cut, 0.05).unwrap();
    assert!((result.mean - 0.4).abs() < 1e-12);
    assert_eq!(result.median, 0.3);
    assert!((result.weighted - 0.5).abs() < 1e-12);
    assert!((result.committee - 2. / 3.).abs() < 1e-12);
    assert!((result.cv.unwrap() - 0.13_f64.sqrt() / 0.4).abs() < 1e-12);
    assert!(result.lower.unwrap() < result.mean && result.upper.unwrap() > result.mean);
    assert!(combine(&p, &[1., 0.], &cut, 0.05).is_err());
    assert!(combine(&p, &[0.; 3], &cut, 0.05).is_err());
    assert!(combine(&p, &[-1., 1., 1.], &cut, 0.05).is_err());
    let classes = vote(&[1, 2, 2, 0, 3, 2]).unwrap();
    assert_eq!(classes, (2, 0.5));
}

#[test]
fn trees_are_fitted_reproducible_and_reloaded() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted};
    let data = TrainingData {
        features: (0..80).map(|i| vec![i as f64, (i % 6) as f64]).collect(),
        labels: (0..80).map(|i| if i > 31 { 1. } else { 0. }).collect(),
        weights: Some(vec![1.; 80]),
        variable_names: vec!["temp".into(), "rain".into()],
        fold_ids: None,
    };
    for name in ["CTA", "RF", "RFd", "GBM", "XGBOOST"] {
        let first = Fitted::learn(name, &data, 0., 0.025).unwrap();
        let model = serde_json::to_vec(&first).unwrap();
        let restored: Fitted = serde_json::from_slice(&model).unwrap();
        let again = Fitted::learn(name, &data, 0., 0.025).unwrap();
        assert_eq!(model, serde_json::to_vec(&again).unwrap());
        assert!(restored.predict(&[64., 0.]) > 0.7, "{name}");
        assert!(restored.predict(&[10., 0.]) < 0.3, "{name}");
        for row in &data.features {
            let s = restored.predict(row);
            assert!((0. ..=1.).contains(&s) && (s - first.predict(row)).abs() < 1e-12);
        }
    }
}

#[test]
fn trees_honor_weights() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted};
    let data = TrainingData {
        features: vec![vec![1.]; 4],
        labels: vec![0., 0., 1., 1.],
        weights: Some(vec![1., 1., 3., 3.]),
        variable_names: vec!["x".into()],
        fold_ids: None,
    };
    assert!(
        (Fitted::learn("CTA", &data, 0., 0.025)
            .unwrap()
            .predict(&[1.])
            - 0.75)
            .abs()
            < 1e-10
    );
}

#[test]
fn nonlinear_models_fit_and_reload() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted};
    let data = TrainingData {
        features: (0..120)
            .map(|i| vec![(i % 20) as f64, (i / 20) as f64])
            .collect(),
        labels: (0..120)
            .map(|i| f64::from((5..15).contains(&(i % 20))))
            .collect(),
        weights: None,
        variable_names: vec!["bio1".to_string(), "bio2".to_string()],
        fold_ids: None,
    };
    for algo in ["MARS", "FDA", "GAM", "MAXNET", "ANN", "DNN"] {
        let m = Fitted::learn(algo, &data, 1., 0.025).unwrap();
        let restored: Fitted = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
        for r in &data.features {
            let score = restored.predict(r);
            assert!(
                (0. ..=1.).contains(&score) && (score - m.predict(r)).abs() < 1e-10,
                "{algo}"
            );
        }
        let middle = m.predict(&[9., 2.]);
        assert!(
            middle > m.predict(&[0., 2.]) + 0.25,
            "{algo} expected higher response in the center, got {middle}"
        );
        assert!(middle > m.predict(&[19., 2.]) + 0.25, "{algo}");
    }
}

#[test]
fn maxent_lambda_prediction() {
    use sdmflow_engine::maxent::Maxent;
    let m = "v0, 1, 0, 2\nv1, 0, -1, 1\nv0*v1, 2, -2, 2\nv0^2, 0.5, 0, 4\n'v0, 1, 0, 2\n";
    let spec=format!("{m}linearPredictorNormalizer, 1\ndensityNormalizer, 4\nnumBackgroundPoints, 20\nentropy, 1\n");
    let model = Maxent::parse(&spec, 2).unwrap();
    let expected = 1. - (-(2.125_f64).exp() / 4.).exp();
    assert!((model.predict(&[1., 0.]) - expected).abs() < 1e-12);
    assert!(Maxent::parse("v0, 1, 0, 2", 1).is_err());
    assert!(Maxent::parse(&spec.replace("v1", "v55"), 2).is_err());
    assert!(Maxent::parse(&spec.replace("v0^2", "bad_feature"), 2).is_err());
}

#[test]
fn response_family_checks() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let mut d = TrainingData {
        features: (0..60).map(|i| vec![i as f64 / 30. - 1.]).collect(),
        labels: vec![],
        weights: None,
        variable_names: vec!["x".into()],
        fold_ids: None,
    };
    for family in ["count", "relative", "abundance"] {
        let expected = |v: f64| match family {
            "count" => {
                if v >= 0. {
                    3.
                } else {
                    1.
                }
            }
            "relative" => 1. / (1. + (-v).exp()),
            _ => 2. + v,
        };
        d.labels = d.features.iter().map(|x| expected(x[0])).collect();
        for algo in ["GLM", "MARS", "GAM", "CTA", "RF", "GBM", "XGBOOST", "DNN"] {
            let model = Fitted::outcome(algo, &d, family, 0., &TreeOptions::default(), 7).unwrap();
            let a = model.predict(&[-0.7]);
            let b = model.predict(&[0.7]);
            assert!(
                a.is_finite() && b.is_finite() && b > a,
                "{family} {algo} {a} {b}"
            );
            if algo == "GLM" && family != "count" {
                assert!((a - expected(-0.7)).abs() < 1e-7)
            }
        }
    }
    d.labels = (0..60).map(|i| (i / 20) as f64).collect();
    for family in ["ordinal", "multiclass"] {
        let fit = Fitted::outcome("CTA", &d, family, 0., &TreeOptions::default(), 1).unwrap();
        assert_eq!(fit.predict(&[-0.8]), 0.);
        assert_eq!(fit.predict(&[0.]), 1.);
        assert_eq!(fit.predict(&[0.8]), 2.);
    }
}

#[test]
fn midpoint_of_classification_split_goes_to_upper_interval() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let t = TrainingData {
        features: (0..24)
            .map(|i| vec![if i < 12 { -1. } else { 1. }])
            .collect(),
        labels: (0..24).map(|i| f64::from(i >= 12)).collect(),
        weights: None,
        variable_names: vec!["x".into()],
        fold_ids: None,
    };
    let m = Fitted::outcome("CTA", &t, "multiclass", 0., &TreeOptions::default(), 1).unwrap();
    assert_eq!(m.predict(&[-1e-6]), 0.);
    assert_eq!(m.predict(&[0.]), 1.);
}

#[test]
fn confidence_scaling_for_biomod2_ensemble_forecasting() {
    use sdmflow_engine::ensemble::biomod_critical;
    for (n, critical) in [
        (2, 3.1824463053),
        (3, 2.7764451052),
        (5, 2.4469118511),
        (8, 2.2621571629),
    ] {
        let c = biomod_critical(n, 0.05).unwrap().unwrap();
        assert!((c * (n as f64).sqrt() - critical).abs() < 1e-7)
    }
    assert_eq!(biomod_critical(1, 0.05).unwrap(), None);
}

#[test]
fn formula_expansion_respects_factor_levels_and_interactions() {
    use sdmflow_engine::design::Encoding;
    let x = (0..20)
        .map(|i| vec![i as f64 / 4., (i % 3) as f64, (i % 5) as f64])
        .collect::<Vec<_>>();
    let e = Encoding::fit(
        &x,
        &["a".into(), "b".into(), "c".into()],
        &["b".into()],
        "quadratic",
        2,
    )
    .unwrap();
    let row = e.transform(&[2., 2., 4.]).unwrap();
    assert_eq!(row.len(), 13);
    assert_eq!(&row[..6], &[2., 4., 0., 1., 4., 16.]);
    assert!(e.transform(&[1., 3., 3.]).is_err());
    assert!(e.transform(&[0., 1.]).is_err());
    let simple = Encoding::fit(
        &x,
        &["a".into(), "b".into(), "c".into()],
        &[],
        "polynomial",
        0,
    )
    .unwrap();
    assert_eq!(
        simple.transform(&[1., 2., 3.]).unwrap(),
        vec![1., 1., 1., 2., 4., 8., 3., 9., 27.]
    );
}

#[test]
fn ordinal_range_changes() {
    let mut r = Range::default();
    let codes = (0..16).map(|i| r.ordinal(i / 4, i % 4)).collect::<Vec<_>>();
    assert_eq!(
        codes,
        [0, 1, 1, 1, -2, -1, 1, 1, -2, -2, -1, 1, -2, -2, -2, -1]
    );
    assert_eq!(r.report()["Loss"], Some(6.));
    assert_eq!(r.report()["Gain"], Some(6.));
    assert_eq!(r.report()["Stable_Pres"], Some(3.));
    assert_eq!(r.report()["Stable_Abs"], Some(1.));
}

fn reference_metric_cases(with_search: bool) {
    let mut data = BTreeMap::<&str, (Vec<f64>, Vec<f64>)>::new();
    for line in fixture!("metric_inputs").lines().skip(1) {
        let fields = line.split(',').collect::<Vec<_>>();
        let pair = data.entry(fields[0]).or_default();
        pair.0.push(fields[1].parse().unwrap());
        pair.1.push(fields[2].parse().unwrap());
    }
    assert_eq!(data.len(), 8);
    let mut failures = vec![];
    let mut n = 0;
    for line in fixture!("metric_scores").lines().skip(1) {
        let fields = line.split(',').collect::<Vec<_>>();
        assert_eq!(fields.len(), 6);
        let key = fields[1].trim_matches('"');
        assert_eq!(fields[5], "\"ok\"");
        let (y, p) = &data[fields[0]];
        let expected = fields[3].parse::<f64>().ok().filter(|v| v.is_finite());
        if (fields[2] == "NA") != with_search {
            continue;
        }
        let cutoff = fields[2].parse().ok();
        let score = if with_search {
            optimized(y, p, 100).unwrap()[key].score
        } else {
            binary(y, p, cutoff.unwrap()).unwrap().biomod[key]
        };
        if with_search {
            let expected_cut = fields[4].parse::<f64>().ok().filter(|t| t.is_finite());
            let found = optimized(y, p, 100).unwrap()[key].cutoff;
            let delta = match (expected_cut, found) {
                (None, None) => 0.,
                (Some(a), Some(b)) => (a - b).abs(),
                _ => f64::INFINITY,
            };
            if delta > 1e-8 {
                failures.push(format!(
                    "{} {} cutoff {:?} != {:?}",
                    fields[0], key, found, expected_cut
                ));
            }
        }
        let error = match (expected, score) {
            (None, None) => 0.,
            (Some(a), Some(b)) => (a - b).abs(),
            _ => f64::INFINITY,
        };
        if error > 1e-8 {
            failures.push(format!(
                "{} {} {} score {:?} != {:?}",
                fields[0], key, fields[2], score, expected
            ));
        }
        n += 1;
    }
    assert_eq!(n, if with_search { 128 } else { 384 });
    assert!(
        failures.is_empty(),
        "{} differences\n{}",
        failures.len(),
        failures.join("\n")
    );
}
#[test]
fn fixed_thresholds_match_eight_reference_distributions() {
    reference_metric_cases(false)
}

#[test]
fn optimized_thresholds_match_eight_reference_distributions() {
    reference_metric_cases(true)
}

#[test]
fn poisson_tree_shrinks_terminal_rates_and_honors_pruning() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let t = TrainingData {
        features: (0..20)
            .map(|i| vec![if i < 10 { -1. } else { 1. }])
            .collect(),
        labels: (0..20).map(|i| if i < 10 { 0. } else { 4. }).collect(),
        weights: None,
        variable_names: vec!["x".into()],
        fold_ids: None,
    };
    let mut settings = TreeOptions {
        cta_xval: 0,
        ..Default::default()
    };
    let fit = Fitted::outcome("CTA", &t, "count", 0., &settings, 1).unwrap();
    assert!((fit.predict(&[-1.]) - 1. / 10.5).abs() < 1e-9);
    assert!((fit.predict(&[1.]) - 41. / 10.5).abs() < 1e-9);
    settings.cta_cp = 1.;
    let pruned = Fitted::outcome("CTA", &t, "count", 0., &settings, 1).unwrap();
    assert_eq!(pruned.predict(&[-1.]), 2.);
    assert_eq!(pruned.predict(&[1.]), 2.);
}

#[test]
fn abundance_cta_cross_validates_nested_subtrees() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let t = TrainingData {
        features: (1..=100).map(|i| vec![i as f64]).collect(),
        labels: (1..=100)
            .map(|i| ((3 * i + i * i) % 7 + if i > 50 { 8 } else { 0 }) as f64)
            .collect(),
        weights: None,
        variable_names: vec!["x".into()],
        fold_ids: None,
    };
    let settings = TreeOptions {
        cta_cp: 0.0001,
        ..Default::default()
    };
    let fit = Fitted::outcome("CTA", &t, "count", 0., &settings, 42).unwrap();
    for (i, x) in t.features.iter().enumerate() {
        let expected = if i < 50 { 3.031351 } else { 10.988649 };
        assert!((fit.predict(x) - expected).abs() < 1e-6);
    }
}
#[test]
fn numerical_network_supports_mse_and_replays_linear_output() {
    use sdmflow_engine::{
        model_trait::TrainingData, models::Fitted, options::Parameters, trees::TreeOptions,
    };
    let t = TrainingData {
        features: (0..100).map(|i| vec![i as f64 / 100.]).collect(),
        labels: (0..100).map(|i| 3. + (i as f64 / 50.)).collect(),
        weights: None,
        variable_names: vec!["x".into()],
        fold_ids: None,
    };
    let params: Parameters =
        serde_json::from_str(r#"{"regression_loss":"mse","decay":0.0}"#).unwrap();
    let fit = Fitted::other_options(
        "DNN",
        &t,
        "abundance",
        0.,
        &TreeOptions::default(),
        42,
        &params,
    )
    .unwrap();
    let replay: Fitted = serde_json::from_slice(&serde_json::to_vec(&fit).unwrap()).unwrap();
    assert!((replay.predict(&[0.5]) - 4.).abs() < 0.15);
    assert!((replay.predict(&[0.5]) - fit.predict(&[0.5])).abs() < 1e-10);
}

#[test]
fn reference_sample_binary_and_cv_use_distinct_rounding_rules() {
    let mut mismatches = BTreeMap::<String, Vec<_>>::new();
    let mut n = 0;
    for line in fixture!("sampling").lines().skip(1) {
        let cols = line
            .split(',')
            .map(|t| t.trim_matches('"'))
            .collect::<Vec<_>>();
        assert_eq!(cols.len(), 9);
        let y = cols[7].bytes().map(|b| b - b'0').collect::<Vec<_>>();
        let expected = cols[8]
            .bytes()
            .map(|b| (b - b'0') as usize)
            .collect::<Vec<_>>();
        let actual = sdmflow_engine::sampling::binary_folds(
            &y,
            cols[2],
            cols[3].parse().unwrap(),
            cols[4].parse().unwrap(),
            cols[5].parse().unwrap(),
            cols[6].parse().unwrap(),
        )
        .unwrap();
        if actual != expected {
            mismatches
                .entry(cols[2].to_string())
                .or_default()
                .push((line, actual));
        }
        n += 1;
    }
    assert_eq!(n, 504);
    for (kind, bad) in &mismatches {
        eprintln!("{kind} {} failures, first {:?}", bad.len(), bad[0]);
    }
    assert!(mismatches.is_empty());
}

#[test]
fn binary_vector_helper_repeats_use_a_separate_explicit_seed() {
    use sdmflow_engine::sampling::binary_folds;
    let y = (0..200).map(|i| (i % 2) as u8).collect::<Vec<_>>();
    let run = |seed, index| binary_folds(&y, "sample", 5, 0.7, seed, index);
    assert_eq!(run(42, 2).unwrap(), run(43, 1).unwrap());
    assert_eq!(run(42, 3).unwrap(), run(44, 1).unwrap());
    assert!(run(i32::MAX as u64, 2).is_err());
}

#[test]
fn count_boosting_uses_log_link_and_distinct_leaf_updates() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let t = TrainingData {
        features: (0..20)
            .map(|i| vec![if i < 10 { 0. } else { 1. }])
            .collect(),
        labels: (0..20).map(|i| if i < 10 { 1. } else { 3. }).collect(),
        weights: None,
        variable_names: vec!["x".into()],
        fold_ids: None,
    };
    let opt = TreeOptions {
        trees: 1,
        gbm_subsample: 1.,
        gbm_shrinkage: 0.5,
        depth: 1,
        shrinkage: 0.5,
        subsample: 1.,
        min_leaf: 1,
        ..Default::default()
    };
    let fit = Fitted::outcome("GBM", &t, "count", 0., &opt, 42).unwrap();
    assert!((fit.predict(&[0.]) - 2f64.sqrt()).abs() < 1e-10);
    assert!((fit.predict(&[1.]) - 6f64.sqrt()).abs() < 1e-10);
    let fit = Fitted::outcome("XGBOOST", &t, "count", 0., &opt, 42).unwrap();
    let shift = 5. / (20. * 0.7f64.exp() + 1.);
    assert!((fit.predict(&[0.]) - 2. * (-shift).exp()).abs() < 1e-10);
    assert!((fit.predict(&[1.]) - 2. * shift.exp()).abs() < 1e-10);
    let reload: Fitted = serde_json::from_slice(&serde_json::to_vec(&fit).unwrap()).unwrap();
    assert_eq!(reload.predict(&[0.]), fit.predict(&[0.]));
    let other = Fitted::outcome("GBM", &t, "abundance", 0., &opt, 42).unwrap();
    assert!((other.predict(&[0.]) - 1.5).abs() < 1e-10);
}

#[test]
fn probit_calibration_matches_weighted_r_and_handles_constant_inputs() {
    use sdmflow_engine::calibration::{prevalence_weights, Probit};
    let y = [0., 0., 1., 0., 1., 0., 0., 1., 1., 0., 1., 1.];
    let p = [
        0.05, 0.1, 0.2, 0.25, 0.28, 0.31, 0.43, 0.5, 0.61, 0.72, 0.81, 0.935,
    ];
    let w = y.map(|i| if i == 1. { 12. } else { 10. });
    let fit = Probit::fit(&y, &p, Some(&w)).unwrap();
    assert!((fit.intercept + 0.9078633412737616).abs() < 1e-8);
    assert!((fit.slope - 2.3828609820290603).abs() < 1e-8);
    assert!((fit.predict(0.35) - 0.4705600973835204).abs() < 1e-8);
    let flat = Probit::fit(&y, &[0.5; 12], Some(&w)).unwrap();
    assert!((flat.predict(0.35) - 12. / 22.).abs() < 1e-8);
    assert!(flat.predict(f64::NAN).is_nan());
    assert!(Probit::fit(&y, &p[..3], None).is_err());
    assert!(Probit::fit(&y, &p, Some(&[0.; 12])).is_err());
    assert_eq!(prevalence_weights(661, 1827, 0.1).unwrap(), (3., 10.));
    assert_eq!(prevalence_weights(661, 1827, 0.75).unwrap(), (83., 10.));
    assert!(prevalence_weights(661, 1827, 1.).is_err());
}

#[test]
fn categorical_forest_uses_one_joint_vote_per_tree() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let t = TrainingData {
        features: (0..90).map(|i| vec![i as f64, (i % 7) as f64]).collect(),
        labels: (0..90).map(|i| (i / 30) as f64).collect(),
        weights: None,
        variable_names: vec!["x".into(), "z".into()],
        fold_ids: None,
    };
    let tree = TreeOptions {
        trees: 27,
        depth: 12,
        mtry: Some(2),
        min_leaf: 1,
        ..Default::default()
    };
    let fit = Fitted::outcome("RF", &t, "multiclass", 0., &tree, 42).unwrap();
    let json = serde_json::to_value(&fit).unwrap();
    assert_eq!(json["kind"], "ClassForest");
    assert_eq!(json["trees"].as_array().unwrap().len(), 27);
    let replay: Fitted = serde_json::from_value(json).unwrap();
    for i in [8, 46, 79] {
        assert_eq!(replay.predict(&t.features[i]), t.labels[i]);
    }
}

#[test]
fn joint_class_gradients_train_all_levels_and_reload() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let t = TrainingData {
        features: (0..180)
            .map(|i| vec![i as f64 / 70., (i % 5) as f64])
            .collect(),
        labels: (0..180).map(|i| (i / 60) as f64).collect(),
        weights: None,
        variable_names: vec!["x".into(), "z".into()],
        fold_ids: None,
    };
    let opt = TreeOptions {
        trees: 4,
        depth: 6,
        subsample: 1.,
        shrinkage: 0.3,
        min_leaf: 1,
        ..Default::default()
    };
    for (algo, kind) in [("XGBOOST", "ClassBoost"), ("DNN", "ClassNetwork")] {
        let fit = Fitted::outcome(algo, &t, "multiclass", 0., &opt, 42).unwrap();
        let json = serde_json::to_value(&fit).unwrap();
        assert_eq!(json["kind"], kind);
        let replay: Fitted = serde_json::from_value(json).unwrap();
        let mut right = 0;
        for (x, y) in t.features.iter().zip(&t.labels) {
            let v = replay.predict(x);
            assert_eq!(v, fit.predict(x));
            right += usize::from(v == *y);
        }
        assert!(right >= 171, "{algo} correct {right}");
    }
}

#[test]
fn factor_metrics_include_unused_levels_in_each_denominator() {
    let checks = [
        (
            vec![0, 0, 1, 1, 2, 2],
            vec![0, 0, 0, 1, 1, 1],
            1. / 3.,
            0.5,
            0.5,
            Some(0.4),
        ),
        (
            vec![0, 0, 1, 1],
            vec![0, 0, 0, 1],
            5. / 9.,
            0.5,
            0.75,
            Some(10. / 19.),
        ),
        (vec![0, 1, 2], vec![1, 2, 0], 0., 0., 0., None),
        (
            vec![0, 0, 1, 1],
            vec![0, 2, 0, 1],
            0.5,
            1. / 3.,
            0.5,
            Some(0.4),
        ),
    ];
    for (a, b, precision, recall, accuracy, f1) in checks {
        let m = classes(&a, &b, 3).unwrap();
        for (k, target) in [
            ("Precision", precision),
            ("Recall", recall),
            ("Accuracy", accuracy),
        ] {
            assert!((m[k].unwrap() - target).abs() < 1e-8);
        }
        assert_eq!(m["F1"].is_some(), f1.is_some());
        if let Some(expected) = f1 {
            assert!((m["F1"].unwrap() - expected).abs() < 1e-8);
        }
    }
}

#[test]
fn categorical_mars_shares_knots_and_scores_all_levels() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let t = TrainingData {
        features: (0..180)
            .map(|i| vec![i as f64 / 70., (i % 5) as f64])
            .collect(),
        labels: (0..180)
            .map(|i| {
                if i % 11 == 0 {
                    ((i + 1) % 3) as f64
                } else {
                    (i / 60) as f64
                }
            })
            .collect(),
        weights: None,
        variable_names: vec!["x".into(), "z".into()],
        fold_ids: None,
    };
    let fit = Fitted::outcome("MARS", &t, "ordinal", 0., &TreeOptions::default(), 42).unwrap();
    let json = serde_json::to_value(&fit).unwrap();
    let parts = json["children"].as_array().unwrap();
    assert_eq!(parts.len(), 3);
    assert_eq!(json["ordered"], false);
    assert!(parts[0]["terms"].as_array().unwrap().len() > 1);
    assert_eq!(parts[0]["terms"], parts[1]["terms"]);
    assert_eq!(parts[0]["terms"], parts[2]["terms"]);
    let replay: Fitted = serde_json::from_value(json).unwrap();
    let right = t
        .features
        .iter()
        .zip(&t.labels)
        .filter(|(x, y)| replay.predict(x) == **y)
        .count();
    assert!(right > 140, "correct {right}");
}

#[test]
fn neural_cpu_reference_matches_cito_initial_updates() {
    use sdmflow_engine::{
        model_trait::TrainingData, models::Fitted, options::Parameters, trees::TreeOptions,
    };
    let d = TrainingData {
        features: (1..=103)
            .map(|i| {
                let x = i as f64;
                vec![x.sin(), x.cos(), x / 103.]
            })
            .collect(),
        labels: (1..=103).map(|i| (i % 3) as f64).collect(),
        weights: None,
        variable_names: vec!["a".into(), "b".into(), "v".into()],
        fold_ids: None,
    };
    for (ep, ref1) in [
        (1, [0.436872124671936, 0.407423436641693]),
        (3, [1.20717418193817, 1.1338769197464]),
    ] {
        let params: Parameters = serde_json::from_value(
            serde_json::json!({"regression_loss":"mse","torch_cpu":true,"decay":0,"epochs":ep}),
        )
        .unwrap();
        let fit =
            Fitted::other_options("DNN", &d, "count", 0., &TreeOptions::default(), 42, &params)
                .unwrap();
        let values = d.features[..2]
            .iter()
            .map(|x| fit.predict(x))
            .collect::<Vec<_>>();
        assert!(
            ref1.iter().zip(&values).all(|(a, b)| (a - b).abs() < 1e-5),
            "epochs={ep} got {values:?}"
        );
    }
}

#[test]
fn binary_cta_returns_probabilities_of_the_cross_validated_subtree() {
    use sdmflow_engine::{model_trait::TrainingData, models::Fitted, trees::TreeOptions};
    let mut d = TrainingData {
        features: vec![],
        labels: vec![],
        weights: None,
        variable_names: vec!["x".into(), "z".into()],
        fold_ids: None,
    };
    for i in 1..=160 {
        let z = (i * 17) % 61;
        d.features.push(vec![i as f64, z as f64]);
        d.labels.push(f64::from(
            (i * 31) % 101 < 25 + 35 * i32::from(i > 60) + 14 * i32::from(z < 20),
        ));
    }
    let fit = Fitted::configured("CTA", &d, 0., 0.025, &TreeOptions::default(), 42).unwrap();
    for x in &d.features {
        let expected = if x[0] < 58.5 { 17. / 58. } else { 64. / 102. };
        assert!((fit.predict(x) - expected).abs() < 1e-12);
    }
}

#[test]
fn cito_selu_cpu_tracks_both_optimizers_and_automatic_batches() {
    use sdmflow_engine::{
        model_trait::TrainingData, models::Fitted, options::Parameters, trees::TreeOptions,
    };
    let d = TrainingData {
        features: (1..=103)
            .map(|i| {
                let x = i as f64;
                vec![x.sin(), x.cos(), x / 103.]
            })
            .collect(),
        labels: (1..=103).map(|i| (i % 3) as f64).collect(),
        weights: None,
        variable_names: vec!["a".into(), "b".into(), "v".into()],
        fold_ids: None,
    };
    let points = include_str!("../../../validation/fixtures/selu_predictions.csv");
    let mut count = 0;
    for optimizer in ["sgd", "adam"] {
        for epoch in [1, 3, 10] {
            let params: Parameters = serde_json::from_value(serde_json::json!({
                "regression_loss":"mse","torch_cpu":true,"decay":0.,"epochs":epoch,
                "dnn_activation":"selu","dnn_optimizer":optimizer,"dnn_auto_batch":true,
                "dnn_sample_sd":true,"learning_rate":0.001
            }))
            .unwrap();
            let model =
                Fitted::other_options("DNN", &d, "count", 0., &TreeOptions::default(), 42, &params)
                    .unwrap();
            let reload: Fitted =
                serde_json::from_slice(&serde_json::to_vec(&model).unwrap()).unwrap();
            for row in points.lines().skip(1) {
                let fields: Vec<_> = row.split(',').collect();
                if fields[0] != optimizer || fields[1] != epoch.to_string() {
                    continue;
                }
                let i = fields[2].parse::<usize>().unwrap() - 1;
                let expected = fields[3].parse::<f64>().unwrap().max(0.);
                let actual = model.predict(&d.features[i]);
                assert_eq!(actual, reload.predict(&d.features[i]));
                assert!(
                    (actual - expected).abs() < 1e-5,
                    "{optimizer} epoch={epoch} row={i}, {actual} vs {expected}"
                );
                count += 1;
            }
        }
    }
    assert_eq!(count, 618);
}
