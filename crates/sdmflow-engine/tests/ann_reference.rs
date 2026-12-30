use sdmflow_engine::{
    model_trait::TrainingData, models::Fitted, options::Parameters, trees::TreeOptions,
};
use serde_json::json;

fn fixture(weighted: bool) -> TrainingData {
    TrainingData {
        features: (0..60)
            .map(|i| vec![(i % 7) as f64 - 3., ((i * 13) % 19) as f64 - 9.])
            .collect(),
        labels: (0..60)
            .map(|i| f64::from(i % 7 == 4 || (i * 13) % 19 > 13))
            .collect(),
        weights: weighted.then(|| {
            (0..60)
                .map(|i| if i % 3 == 1 { 2. } else { 0.75 })
                .collect()
        }),
        variable_names: vec!["x".into(), "z".into()],
        fold_ids: None,
    }
}
fn fit(data: &TrainingData, params: serde_json::Value) -> Result<Fitted, String> {
    let p: Parameters = serde_json::from_value(params).unwrap();
    Fitted::binary_options("ANN", data, 0.05, 0., &TreeOptions::default(), 43, &p)
}

#[test]
fn binary_ann_tracks_real_nnet_numeric_response_and_weights() {
    // R 4.1.2, nnet 7.3-17, population SD, set.seed(43), size=3, decay=.05.
    for (epochs, weighted, reference) in [
        (
            1,
            false,
            [
                0.4230769655520916,
                0.4238115283320432,
                0.4321730243000972,
                0.4508008314233995,
                0.4255477047131255,
                0.4554968841036882,
            ],
        ),
        (
            20,
            true,
            [
                0.0742697109351023,
                0.0960260487790129,
                0.0969042643142358,
                0.7512372378225354,
                0.0912182751790475,
                0.8598309073678073,
            ],
        ),
        (
            300,
            false,
            [
                0.0541556383872063,
                0.0737696379569507,
                0.0808304926386732,
                0.78218860393562,
                0.0697161180294887,
                0.8864534548896712,
            ],
        ),
        (
            300,
            true,
            [
                0.0468887873347407,
                0.1170789944590922,
                0.0655039533000889,
                0.7371590913951207,
                0.0740342046804619,
                0.9288069331147026,
            ],
        ),
    ] {
        let d = fixture(weighted);
        let m = fit(
            &d,
            json!({"ann_optimizer":"nnet","ann_units":3,"decay":0.05,"epochs":epochs}),
        )
        .unwrap();
        let doc = serde_json::to_vec(&m).unwrap();
        let replay: Fitted = serde_json::from_slice(&doc).unwrap();
        for (i, expected) in [0, 3, 15, 29, 44, 54].into_iter().zip(reference) {
            let p = m.predict(&d.features[i]);
            assert!(
                (p - expected).abs() < 1e-5,
                "steps={epochs}, weighted={weighted}, row={i}, {p} vs {expected}"
            );
            assert_eq!(replay.predict(&d.features[i]), p);
        }
    }
}

#[test]
fn ann_nnet_caps_dense_bfgs_workspace() {
    let d = fixture(false);
    let e = fit(&d, json!({"ann_optimizer":"nnet","ann_units":250})).unwrap_err();
    assert!(e.contains("SDMFLOW_ANN_MAX_WEIGHTS"), "{e}");
}

#[test]
fn previous_ann_config_remains_adam_with_unchanged_archives() {
    let d = fixture(false);
    let old = fit(&d, json!({"epochs":5})).unwrap();
    let adam = fit(&d, json!({"ann_optimizer":"adam","epochs":5})).unwrap();
    let Fitted::Network(net) = &old else {
        panic!("expected an ANN");
    };
    assert!(net.nnet_diagnostic().is_none());
    let original = serde_json::to_value(&old).unwrap();
    assert_eq!(original, serde_json::to_value(&adam).unwrap());
    assert!(original.get("nnet").is_none());
    let restored: Fitted = serde_json::from_value(original).unwrap();
    for row in &d.features {
        assert_eq!(old.predict(row), restored.predict(row));
    }
}

#[test]
fn nnet_rejects_overflow_instead_of_reporting_a_stationary_solution() {
    let mut d = fixture(false);
    d.weights = Some(vec![1e200; d.n_samples()]);
    let err = fit(
        &d,
        json!({"ann_optimizer":"nnet","ann_units":3,"decay":0.05,"epochs":300}),
    )
    .unwrap_err();
    assert!(err.contains("SDMFLOW_NET_DIVERGED"), "{err}");
}

#[test]
fn nnet_one_step_reports_the_budget_limit() {
    let d = fixture(false);
    let model = fit(
        &d,
        json!({"ann_optimizer":"nnet","epochs":1,"ann_units":3,"decay":0.05}),
    )
    .unwrap();
    let Fitted::Network(net) = &model else {
        panic!("expected an ANN");
    };
    let report = net.nnet_diagnostic().unwrap();
    let archive = serde_json::to_value(model).unwrap();
    assert_eq!(report, archive["nnet"]);
    assert_eq!(archive["nnet"]["limit"], 1);
    assert_eq!(archive["nnet"]["steps"], 1);
    assert_eq!(archive["nnet"]["converged"], false);
    assert!((archive["nnet"]["objective"].as_f64().unwrap() - 13.876440547938694).abs() < 1e-11);
}
