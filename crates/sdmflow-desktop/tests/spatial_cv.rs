use sdmflow_desktop::project::{execute, prepare, Progress, Project};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::Path};

fn observations(root: &Path) -> Value {
    let file = root.join("地点.csv");
    let mut csv = String::from("species,response,var_a,site,lon,lat\n");
    for i in 0..24 {
        let lon = (i / 2) as f64 + (i % 2) as f64 * 0.0001;
        csv.push_str(&format!("sp,{},{},地点{:02},{lon},0\n", i % 2, i, i / 2));
    }
    fs::write(&file, csv).unwrap();
    json!({"observations":file,"response":"binary","table_columns":["var_a"],
           "models":["GLM"],"weights":"uniform","importance_reps":0,"seed":42,
           "cv":"group","cv_group":"site","folds":4})
}

fn rows(file: impl AsRef<Path>) -> Vec<csv::StringRecord> {
    csv::Reader::from_path(file)
        .unwrap()
        .records()
        .map(Result::unwrap)
        .collect()
}

fn check(cfg: &Value, dir: &Path) -> Result<bool, String> {
    let p: Project = serde_json::from_value(cfg.clone()).unwrap();
    prepare(&p, dir, &Progress::default())
        .map(|s| s.validation_ready)
        .map_err(|e| e.to_string())
}

#[test]
fn group_cv_keeps_sites_together_across_training_and_validation() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let cfg = observations(d);
    let prepared = d.join("pre");
    assert!(check(&cfg, &prepared).unwrap());
    let roles = rows(prepared.join("cv_roles.csv"));
    assert_eq!(roles.len(), 24 * 4);
    for k in 1..=4 {
        let fold = k.to_string();
        let set = |role: &str| -> BTreeSet<_> {
            roles
                .iter()
                .filter(|r| r[2] == fold && &r[3] == role)
                .map(|r| r[5].to_owned())
                .collect()
        };
        let train = set("training");
        let test = set("validation");
        assert!(train.is_disjoint(&test));
        assert_eq!((train.len(), test.len()), (9, 3));
    }
    for line in 2..=25 {
        let source = line.to_string();
        assert_eq!(
            roles
                .iter()
                .filter(|r| r[1] == source && &r[3] == "validation")
                .count(),
            1
        );
    }
    let p: Project = serde_json::from_value(cfg).unwrap();
    let out = d.join("fit");
    execute(&p, &out).unwrap();
    assert_eq!(rows(out.join("cv_roles.csv")), roles);
    for k in 1..=4 {
        let file = out.join(format!("folds/RUN{k}/GLM/predictions.csv"));
        let preds = rows(file);
        assert_eq!(preds.iter().filter(|r| &r[0] == "validation").count(), 6);
        assert_eq!(preds.iter().filter(|r| &r[0] == "calibration").count(), 18);
    }
}

#[test]
fn group_ids_cannot_be_missing_or_leak_into_predictors() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut cfg = observations(d);
    cfg["folds"] = json!(13);
    assert!(check(&cfg, &d.join("few"))
        .unwrap_err()
        .contains("SDMFLOW_CV_GROUP_COUNT"));
    cfg["folds"] = json!(4);
    cfg["cv_group"] = json!("VAR_A");
    assert!(check(&cfg, &d.join("leak"))
        .unwrap_err()
        .contains("SDMFLOW_PREDICTOR_LEAK"));
    cfg["cv_group"] = json!("site");
    let file = d.join("地点.csv");
    let original = fs::read_to_string(&file).unwrap();
    fs::write(&file, original.replacen("地点00", " ", 1)).unwrap();
    assert!(check(&cfg, &d.join("empty"))
        .unwrap_err()
        .contains("SDMFLOW_CV_GROUP_MISSING"));
}

#[test]
fn kilometre_cells_cross_the_dateline_and_keep_neighbors_together() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut cfg = observations(d);
    cfg["cv"] = json!("grid");
    cfg["cv_group"] = Value::Null;
    cfg["cv_block_km"] = json!(10.0);
    let file = d.join("地点.csv");
    let mut data = String::from("species,response,var_a,lon,lat\n");
    for i in 0..24 {
        let lon = 179.999 + (i / 2) as f64 + (i % 2) as f64 * 0.002;
        let lon = if lon >= 180.0 { lon - 360.0 } else { lon };
        data.push_str(&format!("sp,{},{i},{lon},0\n", i % 2));
    }
    fs::write(&file, &data).unwrap();
    let dest = d.join("grid");
    assert!(check(&cfg, &dest).unwrap());
    let roles = rows(dest.join("cv_roles.csv"));
    let mut keys = BTreeSet::new();
    for site in 0..12 {
        let a = (site * 2 + 2).to_string();
        let b = (site * 2 + 3).to_string();
        let held = |source: &str| {
            roles
                .iter()
                .find(|r| &r[1] == source && &r[3] == "validation")
                .map(|r| (r[2].to_owned(), r[5].to_owned()))
                .unwrap()
        };
        assert_eq!(held(&a), held(&b));
        keys.insert(held(&a).1);
    }
    assert_eq!(keys.len(), 12);
    cfg["cv_block_km"] = json!(0);
    assert!(check(&cfg, &d.join("zero"))
        .unwrap_err()
        .contains("SDMFLOW_CV_BLOCK_KM"));
    cfg["cv_block_km"] = json!(10);
    fs::write(&file, data.replacen("179.999", "333333.33", 1)).unwrap();
    assert!(check(&cfg, &d.join("units")).is_err());
}

fn buffered(root: &Path) -> Value {
    let mut cfg = observations(root);
    let mut data = String::from("species,response,var_a,lon,lat,_allData_RUN1,_allData_RUN2\n");
    for i in 0..24 {
        let lon = (i / 2) as f64 + (i % 2) as f64 * 0.0001;
        let first = i != 0 && i != 3;
        let second = i != 4 && i != 7;
        data.push_str(&format!("sp,{},{i},{lon},0,{first},{second}\n", i % 2));
    }
    fs::write(root.join("地点.csv"), data).unwrap();
    cfg["cv"] = json!("calibration");
    cfg["cv_group"] = Value::Null;
    cfg["cv_buffer_km"] = json!(0.3);
    cfg
}

#[test]
fn buffer_rows_are_omitted_from_every_model_in_their_run() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let cfg = buffered(d);
    let pre = d.join("prepared");
    assert!(check(&cfg, &pre).unwrap());
    let out = d.join("models");
    let p: Project = serde_json::from_value(cfg).unwrap();
    execute(&p, &out).unwrap();
    for (run, excluded) in [(1, vec!["3", "4"]), (2, vec!["7", "8"])] {
        let job = format!("PA1_RUN{run}");
        let folder = out.join(&job);
        let roles = rows(folder.join("cv_roles.csv"));
        assert_eq!(roles, rows(pre.join(job).join("cv_roles.csv")));
        assert_eq!(roles.len(), 24);
        assert_eq!(roles.iter().filter(|r| &r[3] == "training").count(), 20);
        assert_eq!(roles.iter().filter(|r| &r[3] == "validation").count(), 2);
        let ids: Vec<_> = roles
            .iter()
            .filter(|r| &r[3] == "excluded")
            .map(|r| {
                assert_eq!(&r[4], "within_buffer");
                assert_eq!(&r[8], "false");
                &r[1]
            })
            .collect();
        assert_eq!(ids, excluded);
        let samples = rows(folder.join("samples.csv"));
        assert_eq!(samples.len(), 22);
        assert!(samples.iter().all(|r| !excluded.contains(&&r[1])));
        let pred = rows(folder.join("folds/RUN1/GLM/predictions.csv"));
        assert_eq!(pred.iter().filter(|r| &r[0] == "calibration").count(), 20);
        assert_eq!(pred.iter().filter(|r| &r[0] == "validation").count(), 2);
        assert!(pred.iter().all(|r| !excluded.contains(&&r[2])));
        let audit: Value =
            serde_json::from_slice(&fs::read(folder.join("cv_design.json")).unwrap()).unwrap();
        assert_eq!(audit["excluded_rows"], 2);
        assert_eq!(audit["full_fit_scope"], "retained_only");
    }
    for root in [out, pre] {
        let mut csv = csv::Reader::from_path(root.join("calibration.csv")).unwrap();
        let mut col = |key: &str| {
            csv.headers()
                .unwrap()
                .iter()
                .position(|v| v == key)
                .unwrap()
        };
        let one = col("_allData_RUN1_allRun");
        let two = col("_allData_RUN2_allRun");
        let samples: Vec<_> = csv.records().map(Result::unwrap).collect();
        let third = samples.iter().find(|r| &r[1] == "3").unwrap();
        assert_eq!((&third[one], &third[two]), ("NA", "TRUE"));
    }
}

#[test]
fn buffer_cannot_be_silently_ignored_on_unsupported_stratification() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = buffered(tmp.path());
    cfg["cv"] = json!("strat_x");
    assert!(check(&cfg, &tmp.path().join("invalid"))
        .unwrap_err()
        .contains("SDMFLOW_CV_BUFFER_MODE"));
}

#[test]
fn external_group_must_be_known_and_disjoint_even_with_different_coordinates() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut cfg = observations(d);
    let eval = d.join("test.csv");
    cfg["evaluation"] = json!(eval);
    fs::write(
        &eval,
        "species,response,var_a,site,lon,lat\nsp,0,32,地点00,55,10\nsp,1,33,异地,57,10\n",
    )
    .unwrap();
    assert!(check(&cfg, &d.join("same-group"))
        .unwrap_err()
        .contains("SDMFLOW_EVALUATION_GROUP_OVERLAP"));
    fs::write(
        &eval,
        "species,response,var_a,lon,lat\nsp,0,32,55,10\nsp,1,33,57,10\n",
    )
    .unwrap();
    assert!(check(&cfg, &d.join("unknown-group"))
        .unwrap_err()
        .contains("SDMFLOW_CV_GROUP_COLUMN"));
    fs::write(
        &eval,
        "species,response,var_a,site,lon,lat\nsp,0,32,异地,55,10\nsp,1,33,异地,57,10\n",
    )
    .unwrap();
    assert!(check(&cfg, &d.join("different")).unwrap());
}

#[test]
fn an_empty_training_buffer_may_be_reviewed_but_not_fitted() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut cfg = buffered(d);
    cfg["cv_buffer_km"] = json!(2500.);
    cfg["calibration_column"] = json!("_allData_RUN1");
    let p: Project = serde_json::from_value(cfg).unwrap();
    let pre = prepare(&p, &d.join("pre"), &Progress::default()).unwrap();
    assert!(!pre.validation_ready);
    assert!(pre.issues[0].contains("SDMFLOW_CV_BUFFER_EMPTY"));
    let out = d.join("model");
    let err = execute(&p, &out).unwrap_err().to_string();
    assert!(err.contains("SDMFLOW_CV_BUFFER_EMPTY"));
    assert!(!out.exists());
}
