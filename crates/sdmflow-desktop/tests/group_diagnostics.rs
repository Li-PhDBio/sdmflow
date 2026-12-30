use sdmflow_desktop::project::{execute, reassemble, restore, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn fixture(root: &Path) -> Value {
    let mut data = String::from("species,response,fold,a,b\n");
    for i in 0..60 {
        let fold = i % 3 + 1;
        let x = if fold == 1 { i + 500 } else { i };
        data.push_str(&format!(
            "test,{},{fold},{x},{}\n",
            usize::from(i >= 30),
            i % 5
        ));
    }
    let file = root.join("samples-input.csv");
    fs::write(&file, data).unwrap();
    json!({"observations":file,"table_columns":["a","b"],"models":["GLM","SRE"],
        "response":"binary","cv":"user","weights":"uniform","member_source":"folds",
        "em_by":"PA+run","importance_reps":0,"seed":42,
        "group_diagnostics":{"groups":["PA1_RUN1"],"variables":["a"],"importance_reps":2,"curve_points":7}})
}

fn run(cfg: &Value, out: &Path) -> Result<(), String> {
    let p: Project = serde_json::from_value(cfg.clone()).map_err(|e| e.to_string())?;
    execute(&p, out).map(|_| ()).map_err(|e| e.to_string())
}

fn doc(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn table(path: impl AsRef<Path>) -> Vec<csv::StringRecord> {
    csv::Reader::from_path(path)
        .unwrap()
        .records()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn only_selected_group_and_variable_get_common_training_diagnostics() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cfg = fixture(root);
    let mut baseline = cfg.clone();
    baseline
        .as_object_mut()
        .unwrap()
        .remove("group_diagnostics");
    run(&baseline, &root.join("control")).unwrap();
    assert!(!root
        .join("control/ensembles/PA1_RUN1/group_diagnostics.json")
        .exists());
    let out = root.join("with");
    run(&cfg, &out).unwrap();
    for file in [
        "models.json",
        "samples.csv",
        "metrics.json",
        "curves.csv",
        "ensembles/PA1_RUN1/group_predictions.csv",
    ] {
        assert_eq!(
            fs::read(out.join(file)).unwrap(),
            fs::read(root.join("control").join(file)).unwrap(),
            "{file}"
        );
    }
    let group = out.join("ensembles/PA1_RUN1");
    let info = doc(group.join("group_diagnostics.json"));
    assert_eq!(info["status"], "complete");
    assert_eq!(info["n"], 40);
    assert_eq!(info["member_ids"], json!(["PA1_RUN1_GLM", "PA1_RUN1_SRE"]));
    assert_eq!(info["variables"], json!(["a"]));
    let ids = table(group.join("group_training.csv"));
    assert_eq!(ids.len(), 40);
    for r in &ids {
        assert_eq!(r.len(), 8);
        let mean = r[4].parse::<f64>().unwrap();
        assert!((mean - r[2].parse::<f64>().unwrap()).abs() < 1e-12);
        assert!(r[6].parse::<f64>().unwrap() <= mean && r[7].parse::<f64>().unwrap() >= mean);
    }
    assert!(ids
        .iter()
        .all(|r| (r[1].parse::<usize>().unwrap() - 2) % 3 != 0));
    let curve = table(group.join("group_curves.csv"));
    assert_eq!(curve.len(), 7);
    assert!(curve
        .iter()
        .all(|r| &r[0] == "a" && (0.0..=1.0).contains(&r[2].parse::<f64>().unwrap())));
    assert_eq!(curve[0][1].parse::<f64>().unwrap(), 1.);
    assert_eq!(curve[6][1].parse::<f64>().unwrap(), 59.);
    let reps = table(group.join("group_importance.csv"));
    assert_eq!(reps.len(), 2);
    assert_eq!(&reps[0][0], "a");
    assert_eq!(&reps[0][2], "44");
    let summary = &info["importance_summary"]["a"];
    assert_eq!(summary["valid"], 2);
    let avg = reps
        .iter()
        .map(|r| r[4].parse::<f64>().unwrap())
        .sum::<f64>()
        / 2.;
    assert!((summary["mean"].as_f64().unwrap() - avg).abs() < 1e-12);
    let comparison = table(out.join("ensembles/diagnostics.csv"));
    assert_eq!(comparison.len(), 1);
    assert_eq!(&comparison[0][1], "PA1_RUN1");
    assert!(!out.join("ensembles/PA1_RUN2/group_curves.csv").exists());
    let html = fs::read_to_string(group.join("report.html")).unwrap();
    assert!(html.contains("group_curves.csv") && html.contains("group_importance.csv"));
    assert!(restore(&out).unwrap().is_some());
    fs::write(group.join("group_curves.csv"), "tampered").unwrap();
    assert!(restore(&out).is_err());
}

#[test]
fn disjoint_fold_training_sets_are_not_replaced_by_validation_or_full_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = fixture(tmp.path());
    cfg["em_by"] = json!("all");
    cfg["group_diagnostics"] = json!({});
    let out = tmp.path().join("none");
    run(&cfg, &out).unwrap();
    let group = out.join("ensembles/all");
    let info = doc(group.join("group_diagnostics.json"));
    assert_eq!(info["status"], "skipped");
    assert_eq!(info["reason"], "no_common_training_rows");
    assert!(!group.join("group_curves.csv").exists());
    assert!(!group.join("group_importance.csv").exists());
}

#[test]
fn aggregate_ignores_zero_weight_folds_and_reassembles_without_refitting() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = fixture(root);
    cfg["em_by"] = json!("all");
    cfg["models"] = json!(["GLM"]);
    cfg["ensemble"] = json!("EMwmean");
    cfg["selection_metric"] = json!("user");
    cfg["user_scores"] = json!({"PA1_RUN1_GLM":1.,"PA1_RUN2_GLM":0.,"PA1_RUN3_GLM":0.});
    cfg["group_diagnostics"] = json!({"importance_reps":1,"curve_points":6});
    let out = root.join("train");
    run(&cfg, &out).unwrap();
    let g = out.join("ensembles/all");
    let result = doc(g.join("group_diagnostics.json"));
    assert_eq!(result["n"], 40);
    assert_eq!(result["member_ids"], json!(["PA1_RUN1_GLM"]));
    let scores = table(g.join("group_predictions.csv"));
    for sample in table(g.join("group_training.csv")) {
        let r = scores
            .iter()
            .find(|r| &r[0] == "calibration" && r.get(2) == sample.get(0))
            .unwrap();
        assert_eq!(r.get(4), sample.get(2));
    }
    let p: Project = serde_json::from_value(cfg).unwrap();
    let redo = root.join("again");
    let model = fs::read(out.join("models.json")).unwrap();
    reassemble(
        &out,
        &p,
        &[root.join("samples-input.csv")],
        &redo,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(model, fs::read(out.join("models.json")).unwrap());
    for file in [
        "group_importance.csv",
        "group_curves.csv",
        "group_training.csv",
    ] {
        assert_eq!(
            fs::read(g.join(file)).unwrap(),
            fs::read(redo.join("ensembles/all").join(file)).unwrap()
        );
    }
}

#[test]
fn repeated_sources_are_intersected_by_sample_identity_not_row_position() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = fixture(tmp.path());
    let input = tmp.path().join("samples-input.csv");
    let mut data = String::from("species,response,fold1,fold2,a,b\n");
    for i in 0..60 {
        data.push_str(&format!(
            "sp,{},{},{},{i},{}\n",
            usize::from(i >= 30),
            i % 3 + 1,
            (i + 1) % 3 + 1,
            i % 5
        ));
    }
    fs::write(&input, data).unwrap();
    cfg["cv_repetitions"] = json!(2);
    cfg["em_by"] = json!("all");
    cfg["chosen_members"] = json!(["PA1_CV1_RUN1_GLM", "PA1_CV2_RUN1_GLM"]);
    cfg["group_diagnostics"] = json!({"importance_reps":0,"curve_points":3});
    let out = tmp.path().join("fit");
    run(&cfg, &out).unwrap();
    let g = out.join("ensembles/all");
    let ids = table(g.join("group_training.csv"));
    assert_eq!(ids.len(), 20);
    assert!(ids
        .iter()
        .all(|r| (r[1].parse::<usize>().unwrap() - 2) % 3 == 1));
    assert!(!g.join("group_importance.csv").exists());
    assert_eq!(table(g.join("group_curves.csv")).len(), 6);
}

#[test]
fn unsafe_requests_are_rejected_before_publishing_results() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = fixture(tmp.path());
    let dest = tmp.path().join("bad");
    for request in [
        json!({"importance_reps":21}),
        json!({"curve_points":1}),
        json!({"importance_reps":0,"curve_points":0}),
        json!({"variables":["a","a"]}),
        json!({"curve_fixed":"all"}),
    ] {
        cfg["group_diagnostics"] = request;
        assert!(run(&cfg, &dest)
            .unwrap_err()
            .contains("SDMFLOW_GROUP_DIAGNOSTICS"));
        assert!(!dest.exists());
    }
}

#[test]
fn single_envelope_curve_handles_support_endpoints_and_undefined_dispersion() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = fixture(tmp.path());
    cfg["models"] = json!(["SRE"]);
    cfg["sre_quantile"] = json!(0.);
    cfg["group_diagnostics"]["importance_reps"] = json!(0);
    let out = tmp.path().join("curve");
    run(&cfg, &out).unwrap();
    let g = out.join("ensembles/PA1_RUN1");
    let values = table(g.join("group_curves.csv"));
    let pred: Vec<_> = values
        .iter()
        .map(|row| row[2].parse::<f64>().unwrap())
        .collect();
    assert_eq!(pred, [0., 0., 0., 0., 1., 1., 1.]);
    for row in values {
        assert_eq!(row.get(2), row.get(4));
        assert!(row.iter().skip(5).all(str::is_empty));
    }
    assert!(!g.join("group_importance.csv").exists());
}

#[test]
fn constant_prediction_is_not_given_an_importance_score() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = fixture(tmp.path());
    let mut data = String::from("species,response,fold,a,b\n");
    for i in 0..60 {
        data.push_str(&format!(
            "test,{},{},{},{}\n",
            usize::from(i >= 30),
            i % 3 + 1,
            i % 2,
            i % 5
        ));
    }
    fs::write(tmp.path().join("samples-input.csv"), data).unwrap();
    cfg["models"] = json!(["SRE"]);
    cfg["sre_quantile"] = json!(0.);
    cfg["group_diagnostics"]["curve_points"] = json!(0);
    let out = tmp.path().join("constant");
    run(&cfg, &out).unwrap();
    let g = out.join("ensembles/PA1_RUN1");
    let info = doc(g.join("group_diagnostics.json"));
    assert_eq!(info["undefined_importance"], 2);
    assert!(info["importance_summary"]["a"]["mean"].is_null());
    assert_eq!(info["importance_summary"]["a"]["missing"], 2);
    assert!(!g.join("group_curves.csv").exists());
    for row in table(g.join("group_importance.csv")) {
        assert_eq!(&row[5], "constant_prediction");
        assert_eq!(&row[4], "");
    }
}

#[test]
fn categorical_response_reports_mode_and_its_frequency_separately() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = fixture(tmp.path());
    cfg["response"] = json!("ordinal");
    cfg["ensemble"] = json!("EMfreq");
    cfg["models"] = json!(["CTA"]);
    cfg["categorical"] = json!(["b"]);
    cfg["group_diagnostics"]["variables"] = json!(["b"]);
    let out = tmp.path().join("class");
    run(&cfg, &out).unwrap();
    let g = out.join("ensembles/PA1_RUN1");
    let info = doc(g.join("group_diagnostics.json"));
    assert_eq!(info["importance_method"], "spearman");
    let curve = table(g.join("group_curves.csv"));
    assert_eq!(curve.len(), 5);
    for (i, row) in curve.iter().enumerate() {
        assert_eq!(row[1].parse::<f64>().unwrap(), i as f64);
        assert!(matches!(row[2].parse::<f64>().unwrap(), 0.0 | 1.0));
        assert_eq!(row[3].parse::<f64>().unwrap(), 1.0);
        assert!(row.iter().skip(4).all(str::is_empty));
    }
}
