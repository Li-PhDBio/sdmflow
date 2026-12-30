use sdmflow_desktop::{
    example,
    project::{self, FoldEvaluation, Progress, Project},
};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn fir(root: &Path) -> Project {
    let src = root.join("欧洲冷杉");
    example::export(&src).unwrap();
    Project::load(&src.join("project.json")).unwrap()
}

#[test]
fn no_refit_runs_ten_fold_tasks_and_never_creates_or_reuses_a_full_model() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let mut p = fir(root);
    p.workers = 2;
    let out = root.join("评估");
    let info = project::evaluate_folds(&p, &out, &Progress::default()).unwrap();
    assert_eq!(
        (info.fits, info.folds, info.records, info.held_out),
        (10, 5, 1234, 1234)
    );
    assert_eq!(info.reused_folds, 0);
    assert!(!info.full_refit);
    assert_eq!(info.execution["jobs"], 10);
    assert_eq!(info.execution["native_jobs"], 10);
    assert_eq!(info.execution["serial_maxent_jobs"], 0);
    let metadata = read(&out.join("validation.json"));
    assert_eq!(metadata["kind"], "validate");
    assert_eq!(metadata["status"], "complete");
    assert_eq!(metadata["full_refit"], false);
    for path in [
        "models.json",
        "current",
        "ensembles",
        "projection",
        "audit.json",
    ] {
        assert!(!out.join(path).exists(), "{path}");
    }
    let metrics = read(&out.join("metrics.json"));
    assert!(metrics.get("ensemble").is_none());
    let catalog = read(&out.join("catalog.json"));
    let members = catalog["members"].as_array().unwrap();
    assert_eq!(members.len(), 10);
    for m in members {
        assert!((1..=5).contains(&m["fold"].as_u64().unwrap()));
        let dir = out.join(m["directory"].as_str().unwrap());
        let audit = read(&dir.join("audit.json"));
        assert_eq!(audit["kind"], "fold");
        assert_eq!(audit["model_sha256"], m["hash"]);
        assert_eq!(
            read(&dir.join("models.json"))["fits"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    let mut samples = csv::Reader::from_path(out.join("samples.csv")).unwrap();
    let header = samples.headers().unwrap();
    assert!(header.iter().any(|h| h == "oof_GLM"));
    assert!(!header
        .iter()
        .any(|h| h.starts_with("full_") || h == "oof_ensemble"));
    assert_eq!(samples.records().count(), 1234);
    assert!(FoldEvaluation::load(&out).unwrap().is_some());
    assert!(project::projection_catalog(&out).is_err());
    let target = root.join("bad");
    assert!(project::forecast(&out, &p.layers, &target, &Progress::default()).is_err());
    assert!(!target.exists());
    let target = root.join("single-fold");
    project::forecast(
        &out.join("folds/RUN1/GLM"),
        &p.layers,
        &target,
        &Progress::default(),
    )
    .unwrap();
    assert!(target.join("current/GLM.tif").is_file());
    let full = root.join("regular");
    project::execute(&p, &full).unwrap();
    let audit = read(&full.join("audit.json"));
    assert_eq!(audit["reused_folds"], 10);
    assert_eq!(audit["reused_full"], 0);
    let regular = read(&full.join("metrics.json"));
    for name in ["GLM", "SRE"] {
        assert_eq!(metrics[name]["out_of_fold"], regular[name]["out_of_fold"]);
        assert_eq!(metrics[name]["folds"], regular[name]["folds"]);
    }
    let replay = root.join("replay");
    let next = project::evaluate_folds(&p, &replay, &Progress::default()).unwrap();
    assert_eq!(next.reused_folds, 10);
    assert!(!replay.join("models.json").exists());
    assert_eq!(read(&replay.join("metrics.json")), metrics);
    fs::write(out.join("folds/RUN1/GLM/models.json"), b"altered").unwrap();
    assert!(FoldEvaluation::load(&out)
        .unwrap_err()
        .to_string()
        .contains("CHECKSUM"));
}

#[test]
fn holdout_excludes_training_only_labels_from_scores_and_never_calls_run_zero() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let mut p = fir(root);
    p.cv = "random".into();
    p.training_fraction = 0.7;
    p.models = vec!["GLM".into()];
    p.tune = true;
    p.grid.insert("GLM".into(), vec![0.1, 0.2]);
    let out = root.join("holdout");
    let info = project::evaluate_folds(&p, &out, &Progress::default()).unwrap();
    assert_eq!(info.folds, 1);
    assert!(info.training_only > 0 && info.held_out > 0);
    assert_eq!(info.records, info.training_only + info.held_out);
    let metrics = read(&out.join("metrics.json"));
    assert_eq!(metrics["GLM"]["tuning"].as_array().unwrap().len(), 1);
    assert_eq!(metrics["GLM"]["tuning"][0]["holdout"], 1);
    assert_eq!(metrics["GLM"]["tuning"][0]["n_train"], info.training_only);
    let mut reader = csv::Reader::from_path(out.join("samples.csv")).unwrap();
    let fields = reader.headers().unwrap();
    let fold = fields.iter().position(|n| n == "fold").unwrap();
    let pred = fields.iter().position(|n| n == "oof_GLM").unwrap();
    let mut held = 0;
    for result in reader.records() {
        let r = result.unwrap();
        if &r[fold] == "0" {
            assert!(r[pred].is_empty());
        } else {
            assert!(r[pred].parse::<f64>().unwrap().is_finite());
            held += 1;
        }
    }
    assert_eq!(held, info.held_out);
}

#[test]
fn fold_only_modes_fail_explicitly_and_cancel_without_publishing() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let p = fir(root);
    let out = root.join("new");
    for (field, value) in [
        ("cv_repetitions", json!(2)),
        ("pa_repetitions", json!(2)),
        ("selection_metric", json!("TSS")),
        ("binary_metrics", json!(["TSS"])),
        ("aoa", json!(true)),
        ("scenarios", json!({"future":p.layers})),
    ] {
        let mut doc = serde_json::to_value(&p).unwrap();
        doc[field] = value;
        let cfg = serde_json::from_value(doc).unwrap();
        let err = project::evaluate_folds(&cfg, &out, &Progress::default()).unwrap_err();
        assert!(err.to_string().starts_with("SDMFLOW_VALIDATE_"), "{err}");
        assert!(!out.exists());
    }
    let cancelled = Progress::default();
    cancelled.cancel();
    assert!(project::evaluate_folds(&p, &out, &cancelled)
        .unwrap_err()
        .to_string()
        .contains("CANCELLED"));
    assert!(!out.exists());
    fs::create_dir(&out).unwrap();
    fs::write(out.join("existing"), b"original").unwrap();
    assert!(project::evaluate_folds(&p, &out, &Progress::default()).is_err());
    assert_eq!(fs::read(out.join("existing")).unwrap(), b"original");
}

#[test]
fn grouped_grid_design_has_no_all_run_records() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let source = root.join("input.csv");
    let mut text = String::from("species,response,site,var_t,var_r\n");
    for i in 0..48 {
        text.push_str(&format!(
            "sp,{},site{},{},{}\n",
            i % 2,
            i / 2,
            i % 7,
            i % 11
        ));
    }
    fs::write(&source, text).unwrap();
    let p = serde_json::from_value(json!({
        "observations":source,"models":["GLM"],"table_columns":["var_t","var_r"],
        "response":"binary","cv":"group","cv_group":"site","folds":3,"weights":"uniform"
    }))
    .unwrap();
    let out = root.join("group");
    let summary = project::evaluate_folds(&p, &out, &Progress::default()).unwrap();
    assert_eq!(summary.fits, 3);
    let design = read(&out.join("cv_design.json"));
    assert_eq!(design["full_fit_rows"], 0);
    assert_eq!(design["full_fit_scope"], "none");
    for row in csv::Reader::from_path(out.join("cv_roles.csv"))
        .unwrap()
        .records()
    {
        assert_eq!(&row.unwrap()[8], "false");
    }
}
