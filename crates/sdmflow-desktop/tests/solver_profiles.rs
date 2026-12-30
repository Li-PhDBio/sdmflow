use sdmflow_desktop::project::{execute, Project};
use serde_json::{json, Value};
use std::fs;

fn config(dir: &std::path::Path) -> Value {
    let f = dir.join("example.csv");
    let mut rows = "species,a,b,fold,response\n".to_owned();
    for i in 0..120 {
        rows.push_str(&format!(
            "test,{},{},{},{}\n",
            i % 23,
            i % 9,
            1 + i % 3,
            usize::from(i % 23 > 10 || i % 7 == 0)
        ));
    }
    fs::write(&f, rows).unwrap();
    json!({"observations":f,"response":"binary","cv":"user","weights":"uniform","workers":1,
        "models":["ANN","MAXNET"],"table_columns":["a","b"],"importance_reps":0,
        "parameters":{"ann_optimizer":"nnet","ann_units":6,"decay":0.05,"epochs":300,
           "maxnet_solver":"glmnet","maxnet_features":"LQ","maxnet_restart":true,"maxnet_iterations":5000}})
}
#[test]
fn optimizer_scopes_and_real_convergence_diagnostics_survive_archive() {
    let t = tempfile::tempdir().unwrap();
    let p: Project = serde_json::from_value(config(t.path())).unwrap();
    let dst = t.path().join("fit");
    execute(&p, &dst).unwrap();
    let d: Value = serde_json::from_slice(&fs::read(dst.join("metrics.json")).unwrap()).unwrap();
    assert_eq!(d["MAXNET"]["convergence"]["solver"], "glmnet");
    assert_eq!(d["MAXNET"]["convergence"]["path_levels"], 200);
    assert_eq!(d["MAXNET"]["convergence"]["limit"], 100000);
    assert_eq!(d["MAXNET"]["convergence"]["adaptive_restart"], false);
    assert_eq!(d["ANN"]["nnet"]["limit"], 300);
    for fold in d["ANN"]["folds"].as_array().unwrap() {
        assert!(fold["nnet"]["steps"].is_number());
        assert!(fold["nnet"]["converged"].is_boolean());
    }
}
#[test]
fn fixed_cito_is_isolated_from_the_legacy_dnn_recipe() {
    let p: Project = serde_json::from_value(
        json!({"models":["DNN"],"response":"binary","dnn_recipe":"cito_matched","tune":true}),
    )
    .unwrap();
    let fixed = p.options_for("DNN");
    assert!(fixed.parameters.dnn_sample_sd && fixed.parameters.torch_cpu);
    assert_eq!(fixed.parameters.epochs, Some(80));
    assert_eq!(fixed.parameters.batch, 32);
    assert_eq!(fixed.parameters.dnn_layers, vec![16, 8]);
    assert_eq!(fixed.parameters.decay, 0.);
    assert_eq!(fixed.parameters.dnn_activation, "tanh");
    assert_eq!(fixed.parameters.dnn_optimizer, "adam");
    assert!(!fixed.tune);
    let mut old = p.clone();
    old.dnn_recipe = "inherit".into();
    old.reference_options = true;
    assert!(!old.options_for("DNN").parameters.dnn_sample_sd);
}
#[test]
fn fixed_solver_rejects_inert_search_axes() {
    let t = tempfile::tempdir().unwrap();
    for (algo, name) in [
        ("ANN", "learning_rate"),
        ("ANN", "batch"),
        ("MAXNET", "maxnet_iterations"),
    ] {
        let mut p = config(t.path());
        p["tune"] = json!(true);
        p["search"] = json!({(algo):{"axes":{(name):[if name=="learning_rate"{0.1}else{100.}]},"budget":1,"folds":2}});
        let cfg: Project = serde_json::from_value(p).unwrap();
        let err = execute(&cfg, &t.path().join(name)).unwrap_err().to_string();
        assert!(err.contains("TUNING_AXIS"), "{err}");
    }
}
