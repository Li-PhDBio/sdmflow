use sdmflow_desktop::project::{self, Project};
use sdmflow_engine::{model_trait::TrainingData, models::Fitted, options::Parameters};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn data(n: usize, p: usize) -> TrainingData {
    TrainingData {
        features: (0..90)
            .map(|i| {
                (0..p)
                    .map(|j| {
                        if j == 0 {
                            i as f64
                        } else {
                            (i * 7 % 19) as f64
                        }
                    })
                    .collect()
            })
            .collect(),
        labels: (0..90).map(|i| f64::from(i < n)).collect(),
        weights: None,
        variable_names: (0..p).map(|i| format!("v{i}")).collect(),
        fold_ids: None,
    }
}
fn fit(data: &TrainingData, classes: &str) -> Result<Fitted, String> {
    let params = Parameters {
        maxnet_features: classes.into(),
        maxnet_iterations: 50,
        ..Default::default()
    };
    Fitted::binary_options("MAXNET", data, 1., 0.025, &Default::default(), 42, &params)
}

#[test]
fn selected_classes_physically_control_terms_and_replay() {
    let sample = data(80, 2);
    for mask in 1u8..16 {
        let choices = [
            ('L', "Linear", 2),
            ('Q', "Square", 2),
            ('P', "Product", 1),
            ('H', "Hinge", 44),
        ];
        let selected: String = choices
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, t)| t.0)
            .collect();
        let model = fit(&sample, &selected).unwrap();
        let encoded = serde_json::to_value(&model).unwrap();
        let terms = encoded["terms"].as_array().unwrap();
        let mut expected = 0;
        for (tag, key, n) in choices {
            let count = if selected.contains(tag) { n } else { 0 };
            assert_eq!(
                terms.iter().filter(|v| v.get(key).is_some()).count(),
                count,
                "{selected}.{key}"
            );
            expected += count;
        }
        assert_eq!(terms.len(), expected);
        assert_eq!(encoded["beta"].as_array().unwrap().len(), expected);
        let reloaded: Fitted = serde_json::from_value(encoded).unwrap();
        assert_eq!(model.predict(&[25., 5.]), reloaded.predict(&[25., 5.]));
        let Fitted::MaximumEntropy(details) = reloaded else {
            panic!("expected native MAXNET")
        };
        assert_eq!(details.feature_classes(), selected);
        assert_eq!(details.feature_count(), expected);
    }
    let predictions = |name: &str| fit(&sample, name).unwrap().predict(&[25., 5.]);
    assert_ne!(predictions("L"), predictions("Q"));
}

#[test]
fn automatic_skips_only_by_legacy_thresholds_and_preserves_saved_parameters() {
    let old: Parameters = serde_json::from_value(json!({"maxnet_penalty":1.0})).unwrap();
    assert_eq!(old.maxnet_features, "auto");
    assert!(serde_json::to_value(&old)
        .unwrap()
        .get("maxnet_features")
        .is_none());
    for (n, p, expected) in [
        (9, 2, "L"),
        (10, 2, "LQ"),
        (14, 2, "LQ"),
        (15, 2, "LQH"),
        (79, 2, "LQH"),
        (80, 2, "LQPH"),
        (80, 1, "LQH"),
    ] {
        let sample = data(n, p);
        let automatic = fit(&sample, "auto").unwrap();
        let explicit = fit(&sample, expected).unwrap();
        assert_eq!(
            serde_json::to_vec(&automatic).unwrap(),
            serde_json::to_vec(&explicit).unwrap()
        );
        let Fitted::MaximumEntropy(model) = automatic else {
            panic!("expected native MAXNET")
        };
        assert_eq!(model.feature_classes(), expected);
    }
    let Fitted::MaximumEntropy(explicit) = fit(&data(9, 2), "PH").unwrap() else {
        panic!("MAXNET")
    };
    assert_eq!(explicit.feature_classes(), "PH");
    assert_eq!(explicit.feature_count(), 45);
}

#[test]
fn invalid_class_strings_and_one_predictor_products_are_rejected() {
    for invalid in [
        "", "Auto", "lq", "LQ ", "QL", "PHL", "LL", "LQHP", "T", "L+P", "LQPHH",
    ] {
        let err = fit(&data(20, 2), invalid).unwrap_err();
        assert!(err.contains("SDMFLOW_MAXNET_FEATURES"), "{invalid}: {err}");
    }
    for invalid in ["P", "LP", "LQPH"] {
        let err = fit(&data(20, 1), invalid).unwrap_err();
        assert!(err.contains("SDMFLOW_MAXNET_PRODUCT"), "{err}");
    }
}

fn configured(root: &Path) -> Value {
    let file = root.join("obs.csv");
    let mut text = String::from("species,response,fold,v0,v1\n");
    for i in 0..90 {
        text.push_str(&format!(
            "sp,{},{},{},{}\n",
            usize::from(i >= 45),
            i % 3 + 1,
            i,
            i * 7 % 19
        ));
    }
    fs::write(&file, text).unwrap();
    json!({"observations":file,"models":["MAXNET"],"cv":"user",
        "response":"binary","weights":"uniform","table_columns":["v0","v1"],"importance_reps":0,
        "parameters":{"maxnet_iterations":50},
        "tune":true,"search":{"MAXNET":{"axes":{"maxnet_features":["L","LQ"],"maxnet_penalty":[0.5,1.0]},
        "budget":4,"folds":2}}})
}

#[test]
fn feature_by_penalty_grid_reaches_inner_folds_and_refit_metadata() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("training");
    let p: Project = serde_json::from_value(configured(tmp.path())).unwrap();
    project::execute(&p, &out).unwrap();
    let results: Value =
        serde_json::from_slice(&fs::read(out.join("metrics.json")).unwrap()).unwrap();
    let record = &results["MAXNET"];
    assert_eq!(
        record["base_settings"]["parameters"]["maxnet_features"],
        "auto"
    );
    assert_eq!(record["tuning"].as_array().unwrap().len(), 4);
    for trial in record["tuning"].as_array().unwrap() {
        let n = trial["holdout"].as_u64().unwrap() as usize;
        let target = if n == 0 {
            record
        } else {
            &record["folds"][n - 1]
        };
        let chosen = &trial["chosen"];
        assert_eq!(
            target["effective_settings"]["parameters"]["maxnet_features"],
            chosen["maxnet_features"]
        );
        assert_eq!(
            target["effective_settings"]["parameters"]["maxnet_penalty"],
            chosen["maxnet_penalty"]
        );
        assert_eq!(
            target["convergence"]["feature_classes"],
            chosen["maxnet_features"]
        );
        let candidates = trial["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 4);
        for feature in ["L", "LQ"] {
            for penalty in [0.5, 1.0] {
                let expected = json!({"maxnet_features":feature,"maxnet_penalty":penalty});
                let candidate = candidates.iter().find(|c| c["value"] == expected).unwrap();
                assert!(candidate["score"].is_number());
                let diagnostics = candidate["convergence"].as_array().unwrap();
                assert_eq!(diagnostics.len(), 2);
                for inner in diagnostics {
                    assert_eq!(inner["status"]["feature_classes"], feature);
                    assert_eq!(
                        inner["status"]["feature_count"],
                        if feature == "L" { 2 } else { 4 }
                    );
                }
            }
        }
    }
}

#[test]
fn every_feature_axis_is_checked_even_before_budget_sampling() {
    let tmp = tempfile::tempdir().unwrap();
    for invalid in ["QL", "P", "TH"] {
        let mut cfg = configured(tmp.path());
        cfg["table_columns"] = json!(["v0"]);
        cfg["search"]["MAXNET"]["axes"]["maxnet_features"] = json!(["L", invalid]);
        cfg["search"]["MAXNET"]["budget"] = json!(1);
        let p = serde_json::from_value(cfg).unwrap();
        let out = tmp.path().join("invalid");
        let err = project::execute(&p, &out).unwrap_err().to_string();
        assert!(err.contains("SDMFLOW_TUNING_AXIS"), "{err}");
        assert!(!out.exists());
    }
}
