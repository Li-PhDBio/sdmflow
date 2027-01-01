//! Prediction targets were independently calculated by spline_fixture.R (bundled R oracle).
//! The irregular design exercises paired hinges and pruning without a random generator.
use sdmflow_engine::{model_trait::TrainingData, models::Fitted};
fn fixture() -> TrainingData {
    let mut features = Vec::new();
    let mut labels = Vec::new();
    for i in 0..360 {
        let x = ((i * 73) % 373) as f64 / 10.;
        let z = ((i * 23 + 17) % 113) as f64 / 5.;
        let p = (0.92 - 0.045 * (x - 11.).abs() - 0.038 * (z - 16.).abs()
            + 0.67 * (x - 30.).max(0.) / 7.)
            .clamp(0.01, 0.97);
        features.push(vec![x, z]);
        labels.push(f64::from((((i * 71 + 5) % 211) as f64) < p * 211.));
    }
    TrainingData {
        features,
        labels,
        variable_names: vec!["x".into(), "z".into()],
        weights: None,
        fold_ids: None,
    }
}
fn check(algo: &str, expected: [f64; 6], tol: f64) {
    let data = fixture();
    let fit = Fitted::learn(algo, &data, 0., 0.025).unwrap();
    let replay: Fitted = serde_json::from_slice(&serde_json::to_vec(&fit).unwrap()).unwrap();
    let query = [
        [3., 11.],
        [10., 18.],
        [17., 20.],
        [28., 2.],
        [33., 15.],
        [36., 7.],
    ];
    let mut worst = 0f64;
    for (row, y) in query.iter().zip(expected) {
        let prob = fit.predict(row);
        assert!(prob.is_finite() && (0.0..=1.0).contains(&prob));
        assert!((prob - replay.predict(row)).abs() < 1e-13);
        worst = worst.max((prob - y).abs());
    }
    assert!(worst < tol, "{algo} max error {worst}");
}
#[test]
fn gam_unscaled_second_differences_match_mgcv() {
    check(
        "GAM",
        [
            0.3816601227984756,
            0.7846304518366906,
            0.5441894722477624,
            0.017919891560999296,
            0.16764431681965378,
            0.06648438679391791,
        ],
        1e-7,
    );
}
#[test]
fn mars_pairwise_forward_and_backward_match_earth() {
    check(
        "MARS",
        [
            0.329587235850536,
            0.8551809360143421,
            0.4671158271807171,
            0.015718315048189425,
            0.16337185186276826,
            0.08277880805165896,
        ],
        2e-6,
    );
}
#[test]
fn fda_posterior_matches_mda_with_mars() {
    check(
        "FDA",
        [
            0.3141393440667929,
            0.8568982714739105,
            0.47116323686693956,
            0.01708220053727937,
            0.16872202161739613,
            0.07575214684687498,
        ],
        2e-6,
    );
}
#[test]
fn legacy_spline_terms_are_replayed_without_refitting() {
    let json = r#"{"kind":"Spline","scale":{"mean":[2.0],"sd":[2.0]},"terms":["Constant",{"Hinge":[0,1.5,-1.0]},{"Linear":0}],"coefficients":[-0.2,0.7,1.5],"bounds":[[-1.5,2.5]],"spline_type":"MARS","family":"binary"}"#;
    let fit: Fitted = serde_json::from_str(json).unwrap();
    for x in [0., 3., 6., 9.] {
        let value = (x - 2.) / 2.;
        let expected = 1. / (1. + (0.2 - 0.7 * (1.5f64 - value).max(0.) - 1.5 * value).exp());
        assert!((fit.predict(&[x]) - expected).abs() < 1e-14);
    }
}

#[test]
fn mars_separation_records_the_stabilized_solve_and_preserves_tied_tails() {
    let mut d = fixture();
    d.labels = d
        .features
        .iter()
        .map(|x| f64::from(x[0] > 28. && x[1] >= 10.))
        .collect();
    let m = Fitted::learn("MARS", &d, 0., 0.025).unwrap();
    let j = serde_json::to_value(&m).unwrap();
    let meta = &j["binomial_fit"];
    assert_eq!(meta["criterion"], "relative_penalized_deviance");
    assert!(meta["iterations"]
        .as_u64()
        .is_some_and(|v| v > 0 && v <= 120));
    assert_eq!(meta["diagonal"], 1e-10);
    assert!(meta["relative_change"].as_f64().unwrap() < 1e-8);
    assert!(meta["boundary_rows"].as_u64().unwrap() > 0);
    let saved: Fitted = serde_json::from_value(j).unwrap();
    for r in &d.features {
        let v = m.predict(r);
        assert!((v - saved.predict(r)).abs() < 1e-13);
        assert!(v > 0. && v < 1.);
    }
    assert!(m.predict(&[34., 18.]) > m.predict(&[4., 4.]));
}
#[test]
fn weighted_additive_predictions_survive_replay() {
    let mut data = fixture();
    data.weights = Some(
        (0..data.labels.len())
            .map(|i| 0.25 + (i % 6) as f64)
            .collect(),
    );
    for kind in ["GAM", "MARS", "FDA"] {
        let f = Fitted::learn(kind, &data, 0., 0.025).unwrap();
        let g: Fitted = serde_json::from_slice(&serde_json::to_vec(&f).unwrap()).unwrap();
        for row in &data.features {
            assert!((f.predict(row) - g.predict(row)).abs() < 1e-11);
        }
    }
}

fn diagnostic(m: &Fitted) -> Option<serde_json::Value> {
    match m {
        Fitted::Spline(s) => s.mars_convergence(),
        _ => panic!("expected a fitted spline"),
    }
}

#[test]
fn mars_boundary_review_is_distinct_from_failure_to_converge() {
    let mut d = fixture();
    d.labels = d
        .features
        .iter()
        .map(|x| f64::from(x[0] > 28. && x[1] >= 10.))
        .collect();
    let m = Fitted::learn("MARS", &d, 0., 0.025).unwrap();
    let evidence = diagnostic(&m).unwrap();
    assert_eq!(evidence["status"], "boundary_fit");
    assert_eq!(evidence["converged"], true);
    assert_eq!(evidence["needs_review"], true);
    assert_eq!(evidence["training_rows"], 360);
    assert_eq!(evidence["limit"], 120);
    assert_eq!(evidence["tolerance"], 1e-8);
    assert_eq!(evidence["diagonal"], 1e-10);
    assert_eq!(evidence["criterion"], "relative_penalized_deviance");
    assert!(evidence["final_change"].as_f64().unwrap() < 1e-8);
    assert!(evidence["boundary_rows"].as_u64().unwrap() > 0);
    let reload: Fitted = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
    assert_eq!(diagnostic(&reload).unwrap(), evidence);
    assert_eq!(reload.predict(&[30., 12.]), m.predict(&[30., 12.]));
}

#[test]
fn legacy_stopping_records_are_distinguished_from_missing_evidence() {
    let d = fixture();
    let m = Fitted::learn("MARS", &d, 0., 0.025).unwrap();
    let mut saved = serde_json::to_value(&m).unwrap();
    let info = diagnostic(&m).unwrap();
    assert_eq!(info["status"], "converged");
    assert_eq!(info["needs_review"], false);
    let old = saved["binomial_fit"].as_object_mut().unwrap();
    for field in ["limit", "converged", "training_rows"] {
        old.remove(field);
    }
    let old: Fitted = serde_json::from_value(saved.clone()).unwrap();
    let record = diagnostic(&old).unwrap();
    assert!(record["training_rows"].is_null());
    assert_eq!(record["converged"], true);
    assert_eq!(record["iterations"], info["iterations"]);
    assert_eq!(old.predict(&[1., 2.]), m.predict(&[1., 2.]));
    saved.as_object_mut().unwrap().remove("binomial_fit");
    let legacy: Fitted = serde_json::from_value(saved).unwrap();
    let unknown = diagnostic(&legacy).unwrap();
    assert!(unknown["converged"].is_null());
    assert_eq!(unknown["status"], "legacy_unknown");
    assert_eq!(unknown["needs_review"], true);
    assert!(unknown["iterations"].is_null());
    assert!(legacy.predict(&[1., 2.]).is_finite());
    for name in ["FDA", "GAM"] {
        assert!(diagnostic(&Fitted::learn(name, &d, 0., 0.025).unwrap()).is_none());
    }
}
