use sdmflow_desktop::project::{evaluate_folds, prepare, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn records(d: &Path, file: &str) -> Vec<Vec<String>> {
    csv::Reader::from_path(d.join(file))
        .unwrap()
        .records()
        .map(|r| r.unwrap().iter().map(str::to_string).collect())
        .collect()
}
fn config(d: &Path) -> Project {
    let f = d.join("raw.csv");
    let mut rows = String::from("species,response,x,y,mask\n");
    for i in 0..48 {
        let role = match i {
            0 | 4 => "NA",
            5 => "",
            3 | 6 | 12 | 19 | 24 | 39 | 44 | 47 => "FALSE",
            _ => "TRUE",
        };
        rows.push_str(&format!(
            "test,{},{},{},{}\n",
            i % 2,
            i * 7 % 53,
            i * 11 % 61,
            role
        ));
    }
    fs::write(&f, rows).unwrap();
    serde_json::from_value(
        json!({"observations":f,"cv":"calibration","calibration_column":"mask","models":["GLM"],
        "response":"binary","weights":"uniform","table_columns":["x","y"]}),
    )
    .unwrap()
}
#[test]
fn excluded_calibration_rows_do_not_change_a_held_prediction_or_appear_as_training() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let p = config(root);
    let progress = Progress::default();
    let pre = root.join("prep");
    let a = root.join("a");
    let b = root.join("b");
    let m = prepare(&p, &pre, &progress).unwrap();
    assert!(m.validation_ready, "{:?}", m.issues);
    let masks = records(&pre, "calibration.csv");
    assert_eq!(masks.iter().filter(|v| v[2] == "NA").count(), 3);
    assert_eq!(masks.iter().filter(|v| v[2] == "TRUE").count(), 37);
    assert!(masks.iter().all(|v| v[3] == "TRUE"));
    let roles = records(&pre, "cv_roles.csv");
    assert_eq!(
        roles
            .iter()
            .filter(|v| v[3] == "excluded" && v[4] == "user_mask")
            .count(),
        3
    );
    let result = evaluate_folds(&p, &a, &progress).unwrap();
    assert_eq!((result.held_out, result.training_only), (8, 37));
    assert_eq!(read(&a.join("validation.json"))["excluded_by_mask"], 3);
    let src = fs::read_to_string(&p.observations).unwrap();
    let mut changed = src.lines().map(str::to_owned).collect::<Vec<_>>();
    for i in [1usize, 5, 6] {
        changed[i] = "test,1,1000000,-9999,NA".into()
    }
    fs::write(&p.observations, changed.join("\n")).unwrap();
    evaluate_folds(&p, &b, &progress).unwrap();
    let scores = |dir: &Path| {
        records(dir, "samples.csv")
            .into_iter()
            .filter(|v| v[3] == "1")
            .map(|v| v[4].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(scores(&a), scores(&b));
}
#[test]
fn na_rm_filters_training_and_evaluation_together_and_reports_original_csv_lines() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut p = config(root);
    p.cv = "kfold".into();
    p.calibration_column = None;
    p.folds = 3;
    let mut raw = fs::read_to_string(&p.observations).unwrap();
    raw.push_str("test,1,NA,5,TRUE\ntest,0,7,,FALSE\n");
    fs::write(&p.observations, &raw).unwrap();
    let eval = root.join("eval.csv");
    fs::write(
        &eval,
        "species,response,x,y\ntest,1,101,201\ntest,0,,202\ntest,0,103,203\n",
    )
    .unwrap();
    p.evaluation = Some(eval);
    let progress = Progress::default();
    assert!(prepare(&p, &root.join("strict"), &progress).is_err());
    let mut json = serde_json::to_value(p).unwrap();
    json["na_rm"] = Value::Bool(true);
    let p: Project = serde_json::from_value(json).unwrap();
    let out = root.join("filtered");
    prepare(&p, &out, &progress).unwrap();
    assert_eq!(records(&out, "samples.csv").len(), 48);
    assert_eq!(records(&out, "evaluation.csv").len(), 2);
    let excluded = records(&out, "excluded_environment.csv");
    assert_eq!(excluded.len(), 3);
    assert_eq!(excluded[0], ["calibration", "50", "missing_environment"]);
    assert_eq!(excluded[2], ["evaluation", "3", "missing_environment"]);
    fs::write(&p.observations, raw.replace(",NA,5,", ",bad,5,")).unwrap();
    assert!(prepare(&p, &root.join("malformed"), &progress).is_err());
}

#[test]
fn training_projection_and_derived_columns_keep_missing_rows_blank() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let p = config(root);
    let mut data = fs::read_to_string(&p.observations).unwrap();
    data.push_str("test,1,NA,3,TRUE\ntest,0,100,,FALSE\n");
    fs::write(&p.observations, data).unwrap();
    let mut cfg = serde_json::to_value(p).unwrap();
    cfg["na_rm"] = json!(true);
    cfg["binary_metrics"] = json!(["TSS"]);
    cfg["models"] = json!(["GLM", "SRE"]);
    cfg["member_source"] = json!("folds");
    cfg["em_by"] = json!("all");
    cfg["ensemble_rules"] =
        json!([{"metric":"AUCroc","threshold":0.,"mode":"reference","method":"EMmean"}]);
    let p: Project = serde_json::from_value(cfg).unwrap();
    let out = root.join("model");
    sdmflow_desktop::project::run_with(&p, &out, &Progress::default()).unwrap();
    let projected = records(&out, "current/predictions.csv");
    assert_eq!(projected.len(), 50);
    assert_eq!(projected[49][0], "51");
    assert!(projected[48..]
        .iter()
        .all(|r| r[1..].iter().all(String::is_empty)));
    let index = read(&out.join("ensembles/index.json"));
    let path = index["groups"][0]["path"].as_str().unwrap();
    let pooled = records(&out, &format!("ensembles/{path}/group_predictions.csv"));
    assert_eq!(pooled.iter().filter(|r| r[0] == "calibration").count(), 37);
    assert_eq!(pooled.iter().filter(|r| r[0] == "validation").count(), 8);
    assert!(pooled
        .iter()
        .all(|r| !matches!(r[1].as_str(), "2" | "6" | "7")));
    let rows = records(
        &out,
        &format!("ensembles/{path}/current/ensemble_outputs.csv"),
    );
    assert_eq!(rows.len(), 50);
    assert_eq!(rows[48][1], "50");
    assert!(rows[48][4].is_empty());
    let mut aoa = p;
    aoa.ensemble_rules.clear();
    aoa.member_source = "full".into();
    aoa.aoa = true;
    aoa.cv = "kfold".into();
    aoa.calibration_column = None;
    aoa.folds = 3;
    let target = root.join("area");
    sdmflow_desktop::project::run_with(&aoa, &target, &Progress::default()).unwrap();
    let predicted = records(&target, "current/predictions.csv");
    assert_eq!(predicted.len(), 50);
    assert!(predicted[49][1..].iter().all(String::is_empty));
}

#[test]
fn diagnostic_scope_changes_exports_but_never_changes_estimates() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut p = config(root);
    p.cv = "kfold".into();
    p.folds = 3;
    p.calibration_column = None;
    p.models = vec!["GLM".into(), "SRE".into()];
    p.importance_reps = 2;
    let ordinary = root.join("all");
    let part = root.join("portion");
    let progress = Progress::default();
    sdmflow_desktop::project::run_with(&p, &ordinary, &progress).unwrap();
    let mut cfg = serde_json::to_value(&p).unwrap();
    cfg["diagnostic_models"] = json!(["SRE"]);
    cfg["importance_variables"] = json!(["x"]);
    cfg["curve_variables"] = json!(["y"]);
    let scoped: Project = serde_json::from_value(cfg.clone()).unwrap();
    sdmflow_desktop::project::run_with(&scoped, &part, &progress).unwrap();
    for name in [
        "samples.csv",
        "models.json",
        "calibration.csv",
        "current/predictions.csv",
    ] {
        assert_eq!(
            fs::read(ordinary.join(name)).unwrap(),
            fs::read(part.join(name)).unwrap(),
            "{name}"
        )
    }
    assert!(records(&part, "model_analysis.csv")
        .iter()
        .all(|r| r[0] == "SRE"));
    assert!(records(&part, "curves.csv")
        .iter()
        .all(|r| r[0] == "SRE" && r[1] == "y"));
    let vars = records(&part, "permutation.csv");
    assert_eq!(vars.len(), 8);
    assert!(vars.iter().all(|r| r[1] == "SRE" && r[5] == "x"));
    assert_eq!(records(&part, "importance.csv").len(), 2);
    let subset = root.join("check");
    evaluate_folds(&scoped, &subset, &progress).unwrap();
    assert_eq!(records(&subset, "permutation.csv").len(), 6);
    cfg["curve_variables"] = json!(["not_a_variable"]);
    let bad: Project = serde_json::from_value(cfg).unwrap();
    assert!(sdmflow_desktop::project::run_with(&bad, &root.join("failed"), &progress).is_err());
}
