use sdmflow_desktop::project::{self, Project};
use sdmflow_engine::models::Fitted;
use serde_json::{json, Value};
use std::{fs, path::Path};

fn setup(root: &Path) -> Value {
    let source = root.join("obs.csv");
    let mut input = String::from("species,response,fold,var_t,var_r\n");
    for i in 0..90 {
        input.push_str(&format!(
            "sp,{},{},{},{}\n",
            usize::from(i >= 45),
            i % 3 + 1,
            i,
            (i * 7) % 19
        ));
    }
    fs::write(&source, input).unwrap();
    json!({"observations":source,"models":["MAXNET"],"table_columns":["var_t","var_r"],
        "response":"binary","cv":"user","weights":"uniform","importance_reps":0,
        "parameters":{"maxnet_penalty":0.001}})
}

fn run(cfg: &Value, dir: &Path) -> Value {
    let p: Project = serde_json::from_value(cfg.clone()).unwrap();
    project::execute(&p, dir).unwrap();
    read(&dir.join("metrics.json"))["MAXNET"].clone()
}

fn read(file: &Path) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

fn check(report: &Value, limit: u64) {
    let state = &report["convergence"];
    assert_eq!(state["limit"], limit);
    assert_eq!(state["tolerance"], 1e-6);
    let iterations = state["iterations"].as_u64().unwrap();
    let change = state["final_change"].as_f64().unwrap();
    assert!((22..=limit).contains(&iterations));
    if state["converged"] == true {
        assert_eq!(state["status"], "converged");
        assert!(change < 1e-6);
    } else {
        assert_eq!(state["status"], "iteration_limit");
        assert_eq!(iterations, limit);
        assert!(change >= 1e-6);
    }
    assert_eq!(
        report["effective_settings"]["parameters"]["maxnet_iterations"],
        limit
    );
}

#[test]
fn absent_or_explicit_default_preserve_predictions_and_model_encoding() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = setup(root);
    let old = root.join("legacy");
    let explicit = root.join("separate/new");
    fs::create_dir(explicit.parent().unwrap()).unwrap();
    let first = run(&cfg, &old);
    cfg["parameters"]["maxnet_iterations"] = json!(600);
    cfg["parameters"]["maxnet_restart"] = json!(false);
    let current = run(&cfg, &explicit);
    for item in ["models.json", "samples.csv", "project.json"] {
        assert_eq!(
            fs::read(old.join(item)).unwrap(),
            fs::read(explicit.join(item)).unwrap()
        );
    }
    assert_eq!(first, current);
    check(&first, 600);
    let mut serial = read(&old.join("models.json"))["fits"][0].clone();
    assert!(serial.get("iteration_limit").is_none());
    let source: Fitted = serde_json::from_value(serial.clone()).unwrap();
    serial.as_object_mut().unwrap().remove("converged");
    serial.as_object_mut().unwrap().remove("final_change");
    serial["iterations"] = json!(37);
    let legacy: Fitted = serde_json::from_value(serial).unwrap();
    assert_eq!(legacy.predict(&[0., 0.]), source.predict(&[0., 0.]));
    let Fitted::MaximumEntropy(model) = legacy else {
        panic!("expected native MAXNET")
    };
    assert_eq!(model.convergence().1, None);
    assert_eq!(model.iteration_limit(), 600);
}

#[test]
fn non_default_caps_survive_reloading_and_never_reuse_another_budget() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = setup(root);
    cfg["selection_metric"] = json!("TSS");
    cfg["em_by"] = json!("all");
    for limit in [50, 701] {
        cfg["parameters"]["maxnet_iterations"] = json!(limit);
        let dir = root.join(format!("cap-{limit}"));
        let report = run(&cfg, &dir);
        let audit = read(&dir.join("audit.json"));
        assert_eq!(audit["reused_folds"], 0);
        assert_eq!(audit["reused_full"], 0);
        check(&report, limit);
        for row in report["folds"].as_array().unwrap() {
            check(row, limit);
        }
        let fits = read(&dir.join("models.json"));
        assert_eq!(fits["fits"][0]["iteration_limit"], limit);
        let fold = read(&dir.join("folds/RUN1/MAXNET/models.json"));
        assert_eq!(fold["fits"][0]["iteration_limit"], limit);
        if limit == 50 {
            assert_eq!(report["convergence"]["converged"], false);
            for folder in [dir.clone(), dir.join("ensembles/all")] {
                let path = folder.join("convergence_warnings.csv");
                let mut table = csv::Reader::from_path(path).unwrap();
                for row in table.records() {
                    let row = row.unwrap();
                    assert_eq!(&row[3], "50");
                    assert_eq!(&row[4], "50");
                }
            }
            for f in ["report.html", "report.md"] {
                let text = fs::read_to_string(dir.join(f)).unwrap();
                assert!(text.contains("50 次迭代上限"));
                assert!(!text.contains("600 次迭代上限"));
            }
        }
    }
}

#[test]
fn high_penalty_converges_at_the_original_earliest_step() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = setup(tmp.path());
    cfg["parameters"] = json!({"maxnet_penalty":10000.0,"maxnet_iterations":20000});
    let out = tmp.path().join("early");
    let report = run(&cfg, &out);
    check(&report, 20000);
    assert_eq!(report["convergence"]["iterations"], 22);
    assert_eq!(report["convergence"]["converged"], true);
    assert!(!out.join("convergence_warnings.csv").exists());
}

#[test]
fn nested_search_records_the_candidate_budget_and_actual_fold_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = setup(tmp.path());
    cfg["tune"] = json!(true);
    cfg["parameters"]["maxnet_restart"] = json!(true);
    cfg["search"] = json!({"MAXNET":{"axes":{"maxnet_iterations":[50,75]},"folds":2,"budget":2}});
    let out = tmp.path().join("inner");
    let report = run(&cfg, &out);
    let rows = report["tuning"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    for fit in rows {
        let fold = fit["holdout"].as_u64().unwrap() as usize;
        let actual = if fold == 0 {
            &report
        } else {
            &report["folds"][fold - 1]
        };
        let chosen = fit["chosen"]["maxnet_iterations"].as_u64().unwrap();
        check(actual, chosen);
        for item in fit["candidates"].as_array().unwrap() {
            let expected = &item["value"]["maxnet_iterations"];
            let inner = item["convergence"].as_array().unwrap();
            assert_eq!(inner.len(), 2);
            for step in inner {
                assert_eq!(&step["status"]["limit"], expected);
                assert_eq!(step["status"]["adaptive_restart"], true);
                assert!(step["status"]["restarts"].is_u64());
            }
        }
    }
}

#[test]
fn invalid_iteration_limits_fail_before_any_model_is_published() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = setup(tmp.path());
    for limit in [0, 49, 20001] {
        cfg["parameters"]["maxnet_iterations"] = json!(limit);
        let p = serde_json::from_value(cfg.clone()).unwrap();
        let out = tmp.path().join("invalid");
        let reason = project::execute(&p, &out).unwrap_err().to_string();
        assert!(reason.contains("SDMFLOW_MAXNET_ITERATIONS"), "{reason}");
        assert!(!out.exists());
    }
    cfg["parameters"]["maxnet_iterations"] = json!(600);
    cfg["tune"] = json!(true);
    cfg["search"] =
        json!({"MAXNET":{"axes":{"maxnet_iterations":[50,100.5]},"folds":2,"budget":1}});
    let p = serde_json::from_value(cfg).unwrap();
    let reason = project::execute(&p, &tmp.path().join("invalid-axis"))
        .unwrap_err()
        .to_string();
    assert!(reason.contains("SDMFLOW_TUNING_AXIS"), "{reason}");
}

#[test]
fn opt_in_restart_preserves_the_known_regularized_solution_and_replays() {
    use sdmflow_engine::{model_trait::TrainingData, options::Parameters};
    // One binary covariate, four equally weighted presences. The smooth derivative
    // is logistic(beta) - 0.75 and the L1 penalty is 0.05, so beta = log(7/3).
    let data = TrainingData {
        features: (0..8).map(|i| vec![f64::from(i >= 4)]).collect(),
        labels: vec![1., 0., 0., 0., 1., 1., 1., 0.],
        weights: None,
        variable_names: vec!["v".into()],
        fold_ids: None,
    };
    let expected = (7_f64 / 3.).ln();
    for enabled in [false, true] {
        let settings = Parameters {
            maxnet_restart: enabled,
            ..Default::default()
        };
        let fit = Fitted::binary_options(
            "MAXNET",
            &data,
            1.,
            0.025,
            &Default::default(),
            42,
            &settings,
        )
        .unwrap();
        let encoded = serde_json::to_value(&fit).unwrap();
        let beta = encoded["beta"][0].as_f64().unwrap();
        assert!((beta - expected).abs() < 1e-4, "{beta}");
        assert_eq!(encoded["converged"], true);
        if enabled {
            assert!(encoded["restart_count"].as_u64().unwrap() > 0);
        } else {
            assert!(encoded.get("restart_count").is_none());
        }
        let replay: Fitted = serde_json::from_value(encoded).unwrap();
        for x in [0., 0.5, 1.] {
            assert_eq!(fit.predict(&[x]), replay.predict(&[x]));
        }
    }
}
