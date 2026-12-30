use sdmflow_desktop::project::{
    execute, forecast, prepare, reassemble, restore, Progress, Project,
};
use serde_json::{json, Value};
use std::{fs, path::Path};
fn data(dir: &Path) -> Value {
    let mut s = String::from("species,response,fold,a,b,lon,lat,train\n");
    for i in 0..180 {
        s.push_str(&format!(
            "sp,{},{},{},{},{},42,{}\n",
            usize::from(i >= 90),
            1 + i % 5,
            i,
            (7 * i) % 23,
            i as f64 / 10.,
            usize::from(i % 5 != 0)
        ));
    }
    let file = dir.join("obs.csv");
    fs::write(&file, s).unwrap();
    json!({"observations":file,"table_columns":["a","b"],"response":"binary","cv":"user","models":["CTA"],"weights":"uniform","importance_reps":0,"workers":2,"folds":5})
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn run(cfg: &Value, target: &Path) -> Result<(), String> {
    let p: Project = serde_json::from_value(cfg.clone()).map_err(|e| e.to_string())?;
    execute(&p, target).map(|_| ()).map_err(|e| e.to_string())
}
fn predictions(dir: &Path) -> Vec<f64> {
    let mut r = csv::Reader::from_path(dir.join("current/predictions.csv")).unwrap();
    let j = r
        .headers()
        .unwrap()
        .iter()
        .position(|s| s == "ensemble")
        .unwrap();
    r.records()
        .map(|row| row.unwrap()[j].parse().unwrap())
        .collect()
}
#[test]
fn six_equal_scores_never_exceed_one_even_after_reload() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = data(root);
    p["member_source"] = json!("both");
    p["ensemble"] = json!("EMwmean");
    p["em_by"] = json!("all");
    p["selection_metric"] = json!("user");
    p["user_scores"] = json!({"PA1_allRun_CTA":1,"PA1_RUN1_CTA":1,"PA1_RUN2_CTA":1,"PA1_RUN3_CTA":1,"PA1_RUN4_CTA":1,"PA1_RUN5_CTA":1});
    let dst = root.join("base");
    run(&p, &dst).unwrap();
    let group = dst.join("ensembles/all");
    let first = predictions(&group);
    assert!(first.iter().all(|x| (0.0..=1.0).contains(x)));
    let replay = root.join("replay");
    forecast(
        &group,
        &[root.join("obs.csv")],
        &replay,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(first, predictions(&replay));
    let w = read(&group.join("members.json"))["weights"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .sum::<f64>();
    assert!((w - 1.).abs() < 1e-12);
}
#[test]
fn masks_and_cross_fold_duplicates_are_not_predictors() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = data(root);
    p["cv"] = json!("calibration");
    p["calibration_column"] = json!("trAin");
    p["table_columns"] = json!(["a", "b", "TRAIN"]);
    let err = run(&p, &root.join("leak")).unwrap_err();
    assert!(err.contains("PREDICTOR_LEAK"), "{err}");
    let mut p = data(root);
    let file = root.join("obs.csv");
    let s = fs::read_to_string(&file).unwrap();
    let duplicate = s.lines().nth(1).unwrap().replacen("sp,0,1,", "sp,0,2,", 1);
    fs::write(&file, format!("{s}{duplicate}\n")).unwrap();
    p["deduplicate"] = json!(true);
    let cfg: Project = serde_json::from_value(p.clone()).unwrap();
    assert!(prepare(&cfg, &root.join("check"), &Progress::default()).is_err());
    let err = run(&p, &root.join("conflict")).unwrap_err();
    assert!(err.contains("DUPLICATE"), "{err}");
    fs::write(&file, format!("{s}{}\n", s.lines().nth(1).unwrap())).unwrap();
    run(&p, &root.join("fixed")).unwrap();
    assert_eq!(read(&root.join("fixed/audit.json"))["n_observations"], 180);
}
#[test]
fn reject_changed_batch_root_before_reassembly() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut cfg = data(root);
    cfg["cv"] = json!("kfold");
    cfg["cv_repetitions"] = json!(2);
    cfg["em_by"] = json!("all");
    let mut p: Project = serde_json::from_value(cfg).unwrap();
    let base = root.join("base");
    execute(&p, &base).unwrap();
    let file = base.join("project.json");
    let mut saved = read(&file);
    saved["response"] = json!("count");
    fs::write(&file, saved.to_string()).unwrap();
    p.selection_dataset = "calibration".into();
    let bad = root.join("bad");
    let e = reassemble(
        &base,
        &p,
        &[root.join("obs.csv")],
        &bad,
        &Progress::default(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("CHECKSUM"));
    assert!(!bad.exists());
}
#[test]
fn rules_have_separate_groups_and_common_validation_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = data(root);
    p["em_by"] = json!("PA+run");
    p["member_source"] = json!("folds");
    p["models"] = json!(["GLM", "CTA"]);
    p["ensemble_rules"] = json!([
        {"metric":"AUCroc","method":"EMmean","mode":"absolute","threshold":0.0},
        {"metric":"TSS","method":"EMwmean","mode":"reference","threshold":0.0},
        {"metric":"AUCroc","method":"EMmedian","mode":"reference","threshold":1.0}
    ]);
    let dst = root.join("out");
    run(&p, &dst).unwrap();
    let index = read(&dst.join("ensembles/index.json"));
    let groups = index["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 15);
    assert_eq!(groups.iter().filter(|g| g["active"] == false).count(), 5);
    for g in groups.iter().filter(|g| g["active"] == true) {
        let path = dst.join("ensembles").join(g["path"].as_str().unwrap());
        let policy = fs::read_to_string(path.join("ensemble_policy.csv")).unwrap();
        assert!(policy.contains("actual_cutoff") && policy.contains("reference_cutoff"));
        let mut diffs =
            csv::Reader::from_path(path.join("projection/ensemble_differences.csv")).unwrap();
        let rows: Vec<std::collections::HashMap<String, String>> =
            diffs.deserialize().map(Result::unwrap).collect();
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .all(|r| r["scenario"] == "current" && r["common"] == "180"));
        assert_eq!(rows[0]["method"], "EMca");
        assert_eq!(rows[1]["method"], "EMwmean");
        let scores = read(&path.join("metrics.json"));
        assert_eq!(scores["validation"]["n"], 36);
        assert_eq!(scores["calibration"]["n"], 144);
        assert!(scores["validation"]["raw"]["AUCroc"].as_f64().unwrap() >= 0.9);
        assert!(scores["evaluation"]["raw"].is_null());
    }
    assert!(restore(&dst).unwrap().is_some());
    let p: Project = serde_json::from_value(p).unwrap();
    let redo = root.join("again");
    reassemble(
        &dst,
        &p,
        &[root.join("obs.csv")],
        &redo,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(
        read(&redo.join("ensembles/index.json"))["groups"],
        index["groups"]
    );
}

#[test]
fn custom_scores_do_not_claim_evaluation_or_validation_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = data(root);
    cfg["em_by"] = json!("all");
    cfg["member_source"] = json!("folds");
    cfg["selection_metric"] = json!("user");
    cfg["user_scores"] = json!({"PA1_RUN1_CTA":1});
    let out = root.join("selected");
    run(&cfg, &out).unwrap();
    let group = out.join("ensembles/all");
    let doc = read(&group.join("metrics.json"));
    assert_eq!(doc["custom_selection"], true);
    assert_eq!(doc["validation_used_for_selection"], false);
    assert_eq!(doc["evaluation_used_for_selection"], false);
    assert!(restore(&group).unwrap().is_some());
    fs::write(group.join("group_predictions.csv"), b"tampered").unwrap();
    assert!(restore(&group).is_err());
}
#[test]
fn aliases_cannot_duplicate_a_predictor() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = data(tmp.path());
    cfg["table_columns"] = json!(["a", "A", "b"]);
    assert!(run(&cfg, &tmp.path().join("bad")).is_err());
}
#[test]
fn invalid_or_duplicate_rules_fail_before_training() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = data(tmp.path());
    let r = json!({"metric":"TSS","method":"EMca","mode":"reference","threshold":0.4});
    for rules in [
        json!([r, r]),
        json!([{"metric":"TSS","mode":"reference","method":"EMca"}]),
        json!([{"metric":"../escape","mode":"absolute","method":"EMmean"}]),
        json!([{"metric":"RMSE","mode":"absolute","method":"EMmean"}]),
        json!([{"metric":"TSS","mode":"absolute","method":"EMfreq"}]),
    ] {
        cfg["ensemble_rules"] = rules;
        let out = tmp.path().join("bad");
        assert!(run(&cfg, &out).is_err());
        assert!(!out.exists());
    }
}
#[test]
fn regressions_use_strict_best_plus_tolerance_and_decay() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = data(root);
    cfg["response"] = json!("count");
    cfg["models"] = json!(["GLM", "CTA"]);
    cfg["em_by"] = json!("all");
    cfg["weight_decay"] = json!(10);
    cfg["user_scores"] = json!({"PA1_allRun_GLM":1.,"PA1_allRun_CTA":2.});
    cfg["ensemble_rules"] = json!([
        {"metric":"RMSE","method":"EMmean","mode":"reference","threshold":0},
        {"metric":"user","method":"EMwmean","mode":"absolute","threshold":1}
    ]);
    let out = root.join("out");
    run(&cfg, &out).unwrap();
    assert_eq!(read(&out.join("ensembles/index.json"))["active"], 1);
    let group = out.join("ensembles/rule02_user_EMwmean/all");
    let report = read(&group.join("members.json"));
    assert!((report["weights"][0].as_f64().unwrap() - 10. / 11.).abs() < 1e-12);
    for row in csv::Reader::from_path(group.join("current/predictions.csv"))
        .unwrap()
        .records()
    {
        let row = row.unwrap();
        let x = |i: usize| row[i].parse::<f64>().unwrap();
        assert!((x(3) - (x(1) * 10. + x(2)) / 11.).abs() < 1e-12);
    }
}

#[test]
fn duplicate_score_keys_do_not_depend_on_json_order() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("settings.json");
    for scores in [r#"{"A":0.2,"A":0.9}"#, r#"{"A":0.9,"A":0.2}"#] {
        fs::write(&src, format!(r#"{{"user_scores":{scores}}}"#)).unwrap();
        assert!(Project::load_assembly(&src)
            .unwrap_err()
            .to_string()
            .contains("DUPLICATE_SCORE"));
    }
}

#[test]
fn selected_reports_distinguish_primary_and_companion_weights() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = data(root);
    cfg["em_by"] = json!("all");
    cfg["models"] = json!(["GLM", "SRE"]);
    cfg["ensemble_rules"] =
        json!([{"metric":"AUCroc","method":"EMmean","mode":"reference","threshold":0.0}]);
    let dst = root.join("fit");
    run(&cfg, &dst).unwrap();
    let group = dst.join("ensembles/rule01_AUCroc_EMmean/all");
    let got = read(&group.join("members.json"));
    assert_eq!(got["primary_weights"], json!([0.5, 0.5]));
    assert_eq!(got["weights"], json!([1., 0.]));
    assert_eq!(
        read(&group.join("project.json"))["ensemble_rules"],
        cfg["ensemble_rules"]
    );
    let index = fs::read_to_string(dst.join("ensembles/scores.csv")).unwrap();
    assert!(index.contains("calibration") && index.contains("AUCroc"));
}
#[test]
fn same_fold_external_evaluation_and_reassembly_without_observations() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = data(root);
    let mut csv = String::from("species,response,a,b,lon,lat\n");
    for i in 0..28 {
        csv.push_str(&format!(
            "sp,{},{},{},{},40\n",
            usize::from(i % 2 == 1),
            i % 2 * 170,
            i,
            35 + i
        ));
    }
    let ext = root.join("eval.csv");
    fs::write(&ext, csv).unwrap();
    cfg["evaluation"] = json!(ext);
    cfg["member_source"] = json!("folds");
    cfg["em_by"] = json!("all");
    cfg["selection_dataset"] = json!("evaluation");
    let dst = root.join("fit");
    run(&cfg, &dst).unwrap();
    let g = dst.join("ensembles/all");
    let metrics = read(&g.join("metrics.json"));
    assert_eq!(metrics["validation"]["n"], 0);
    assert_eq!(metrics["calibration"]["n"], 0);
    assert_eq!(metrics["evaluation"]["n"], 28);
    assert_eq!(metrics["evaluation_used_for_selection"], true);
    assert_eq!(metrics["validation_used_for_selection"], false);
    fs::rename(&ext, root.join("retired.csv")).unwrap();
    let p: Project = serde_json::from_value(cfg).unwrap();
    let again = root.join("again");
    reassemble(
        &dst,
        &p,
        &[root.join("obs.csv")],
        &again,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(metrics, read(&again.join("ensembles/all/metrics.json")));
}

#[test]
fn default_batch_group_is_reloadable_and_uses_stable_identifiers() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = data(root);
    cfg["em_by"] = json!("all");
    cfg["cv"] = "kfold".into();
    cfg["cv_repetitions"] = json!(2);
    let dst = root.join("batch");
    run(&cfg, &dst).unwrap();
    let group = dst.join("ensembles/all");
    let report = read(&group.join("members.json"));
    assert_eq!(
        report["member_ids"],
        json!(["PA1_CV1_allRun_CTA", "PA1_CV2_allRun_CTA"])
    );
    assert_eq!(
        read(&group.join("metrics.json"))["same_training_set"],
        false
    );
    let out = root.join("replayed");
    forecast(&group, &[root.join("obs.csv")], &out, &Progress::default()).unwrap();
    assert_eq!(predictions(&group), predictions(&out));
}

#[test]
fn scenario_names_use_exact_reserved_words_before_work_starts() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = data(root);
    for (i, name) in [
        "folds",
        "Ensembles",
        "CURRENT",
        "COM1",
        "lpt9",
        "community",
        "combined_2050",
        "LPT_future",
    ]
    .into_iter()
    .enumerate()
    {
        cfg["scenarios"] = json!({(name):[root.join("obs.csv")]});
        let p: Project = serde_json::from_value(cfg.clone()).unwrap();
        let ok = prepare(&p, &root.join(format!("check{i}")), &Progress::default()).is_ok();
        assert_eq!(ok, i >= 5, "{name}");
    }
}
#[test]
fn moving_an_export_does_not_orphan_nested_models() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/abies-alba/project.json");
    let mut p = Project::load(&source).unwrap();
    let template = root.join("template.tif");
    fs::copy(&p.layers[0], &template).unwrap();
    p.template = Some(template.clone());
    p.member_source = "folds".into();
    p.em_by = "all".into();
    p.cv_repetitions = 2;
    let base = root.join("fit");
    execute(&p, &base).unwrap();
    let package = root.join("copy");
    sdmflow_desktop::project::export_portable(&base, &package, &Progress::default()).unwrap();
    let moved = root.join("移动 后");
    fs::rename(package, &moved).unwrap();
    fs::remove_file(template).unwrap();
    let copy = Project::load(&moved.join("project.json")).unwrap();
    for (i, path) in ["PA1_RUN1", "PA1_RUN2/folds/RUN2/GLM", "ensembles/all"]
        .iter()
        .enumerate()
    {
        let dir = moved.join(path);
        let nested = Project::load(&dir.join("project.json")).unwrap();
        assert!(nested.template.as_ref().unwrap().is_file(), "{path}");
        forecast(
            &dir,
            &copy.layers,
            &root.join(format!("replay{i}")),
            &Progress::default(),
        )
        .unwrap();
    }
}
#[test]
fn relative_cli_paths_are_saved_as_reopenable_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("input");
    fs::create_dir(&dir).unwrap();
    let mut cfg = data(&dir);
    cfg["observations"] = json!("obs.csv");
    fs::write(dir.join("job.json"), cfg.to_string()).unwrap();
    let ok = std::process::Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
        .current_dir(root)
        .args(["--project", "input/job.json", "output"])
        .status()
        .unwrap();
    assert!(ok.success());
    let p = Project::load(&root.join("output/project.json")).unwrap();
    assert!(p.observations.is_file());
    sdmflow_desktop::project::export_portable(
        &root.join("output"),
        &root.join("moved"),
        &Progress::default(),
    )
    .unwrap();
}

#[test]
fn maxnet_diagnostics_cover_folds_full_reloads_and_batches() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = data(root);
    cfg["models"] = json!(["MAXNET"]);
    cfg["selection_metric"] = json!("TSS");
    cfg["em_by"] = json!("all");
    let dst = root.join("fit");
    run(&cfg, &dst).unwrap();
    let doc = read(&dst.join("metrics.json"));
    let full = &doc["MAXNET"]["convergence"];
    for c in doc["MAXNET"]["folds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["convergence"])
        .chain([full])
    {
        assert_eq!(c["limit"], 600);
        assert!(c["final_change"].as_f64().unwrap().is_finite());
        if c["converged"] == false {
            assert_eq!(c["iterations"], 600);
            assert!(dst.join("convergence_warnings.csv").is_file());
        }
    }
    if full["converged"] == false {
        assert!(dst.join("ensembles/all/convergence_warnings.csv").is_file());
        assert!(fs::read_to_string(dst.join("report.html"))
            .unwrap()
            .contains("MAXNET"));
    }
    cfg["cv"] = json!("kfold");
    cfg["cv_repetitions"] = json!(2);
    let batch = root.join("batch");
    run(&cfg, &batch).unwrap();
    let any = (1..=2).any(|i| {
        batch
            .join(format!("PA1_RUN{i}/convergence_warnings.csv"))
            .is_file()
    });
    assert_eq!(batch.join("convergence_warnings.csv").is_file(), any);
}
