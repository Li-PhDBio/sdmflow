use sdmflow_desktop::project::{execute, restore, Project};
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::Path};
type Row = HashMap<String, String>;
fn read(root: &Path, file: &str) -> Vec<Row> {
    csv::Reader::from_path(root.join(file))
        .unwrap()
        .deserialize()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn independent_scores_do_not_leak_into_validation_summaries() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for name in ["train", "test"] {
        let offset = if name == "test" { 120 } else { 0 };
        let mut text = "species,response,fold,var_t,var_r\n".to_owned();
        for i in 0..90 {
            text.push_str(&format!(
                "S,{},{},{},{}\n",
                i % 3,
                1 + (i / 3) % 3,
                (i * 17) % 31,
                i + offset
            ));
        }
        fs::write(root.join(format!("{name}.csv")), text).unwrap();
    }
    let p:Project=serde_json::from_value(json!({"observations":root.join("train.csv"),"evaluation":root.join("test.csv"),
        "models":["CTA","RF"],"cv":"user","response":"ordinal","ensemble":"EMmode","weights":"uniform",
        "tree":{"trees":11},"table_columns":["var_t","var_r"],"workers":3,"importance_reps":2})).unwrap();
    let out = root.join("output");
    execute(&p, &out).unwrap();
    assert_eq!(read(&out, "metric_guide.csv").len(), 4);
    let positions = read(&out, "permutation.csv");
    assert_eq!(positions.len(), 2 * 4 * 2 * 2);
    assert!(positions.iter().all(|r| r["method"] == "spearman"));
    let scores = read(&out, "evaluation_summary.csv");
    for (partition, scope, n) in [
        ("validation", "folds", "3"),
        ("evaluation", "full", "1"),
        ("evaluation", "all", "4"),
        ("calibration", "all", "4"),
    ] {
        let row = scores
            .iter()
            .find(|r| {
                r["scope"] == scope
                    && r["partition"] == partition
                    && r["group_by"] == "algo"
                    && r["group"] == "RF"
                    && r["metric"] == "Accuracy"
            })
            .unwrap();
        assert_eq!(row["count"], n);
        if n == "1" {
            assert!(row["sd"].is_empty());
        }
    }
    assert!(scores.iter().all(|r| r["scale"] == "raw"));
    let html = fs::read_to_string(out.join("statistics.html")).unwrap();
    assert!(
        html.contains("独立评估集") && html.contains("Spearman") && html.contains("按折号分组")
    );
    fs::write(out.join("statistics.html"), "modified").unwrap();
    assert!(restore(&out).is_err());
}

#[test]
fn grouping_respects_model_availability_and_preserves_nulls() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = root.join("data.csv");
    let mut data = "species,response,var_a,var_b\n".to_owned();
    for i in 0..140 {
        data.push_str(&format!(
            "=private,{}, {},{}\n",
            if i < 40 { "1" } else { "NA" },
            i % 19,
            i * 37 % 89
        ));
    }
    fs::write(&file, data).unwrap();
    let mut p:Project=serde_json::from_value(json!({"observations":file,"response":"presence",
        "models":["GLM","SRE"],"models_pa":{"GLM":[1,2],"SRE":[2]},"pa_repetitions":2,"background":40,
        "folds":3,"table_columns":["var_a","var_b"],"importance_reps":0,"workers":3})).unwrap();
    p.em_by = "PA+run".into();
    let out = root.join("grouped");
    execute(&p, &out).unwrap();
    assert!(read(&out, "importance_summary.csv").is_empty());
    let html = fs::read_to_string(out.join("statistics.html")).unwrap();
    assert!(html.contains("未请求置换") && html.contains("按背景组分组"));
    let records = read(&out, "evaluation_summary.csv");
    for (group, n) in [("PA1", "3"), ("PA2", "6")] {
        let row = records
            .iter()
            .find(|r| {
                r["group_by"] == "PA"
                    && r["scope"] == "folds"
                    && r["group"] == group
                    && r["partition"] == "validation"
                    && r["metric"] == "AUCroc"
                    && r["scale"] == "raw"
            })
            .unwrap();
        assert_eq!(row["count"], n);
    }
    assert!(!records
        .iter()
        .any(|r| r["group_by"] == "PA+algo" && r["group"] == "PA1 · SRE"));
    let nulls = records
        .iter()
        .filter(|r| r["metric"] == "MPA")
        .collect::<Vec<_>>();
    assert!(
        !nulls.is_empty()
            && nulls
                .iter()
                .all(|r| r["count"] == "0" && r["mean"].is_empty() && !r["missing"].is_empty())
    );
    assert!(read(&out, "group_scores.csv")
        .iter()
        .all(|r| !r["full_name"].starts_with('=')));
    let audit: Value =
        serde_json::from_slice(&fs::read(out.join("artifacts.json")).unwrap()).unwrap();
    assert!(audit["evaluation_summary.csv"].is_string());
}

#[test]
fn incompatible_metrics_fail_before_a_training_job_starts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let csv = root.join("data.csv");
    fs::write(&csv, "species,response,x\nA,0,0\nA,1,1\n").unwrap();
    for (field, key) in [
        ("selection_metric", "RMSE"),
        ("tuning_metric", "Accuracy"),
        ("tuning_metric", "MPA"),
        ("selection_metric", "extra"),
    ] {
        let mut json = json!({"observations":csv,"response":"binary","models":["GLM"],"tune":true,"table_columns":["x"]});
        json[field] = json!(key);
        let project: Project = serde_json::from_value(json).unwrap();
        let err = execute(&project, &root.join("invalid"))
            .err()
            .unwrap()
            .to_string();
        assert!(
            err.contains("SDMFLOW_UNKNOWN_METRIC") && err.contains(key),
            "{err}"
        );
        assert!(!root.join(".sdmflow-cache").exists());
    }
}

#[test]
fn metric_lookup_works_before_loading_an_engineering_project() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("metrics.csv");
    let cli = |kind: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
            .current_dir(dir.path())
            .arg("--metrics")
            .arg(kind)
            .arg(&target)
            .status()
            .unwrap()
    };
    assert!(!cli("bad").success());
    assert!(!target.exists());
    assert!(cli("binary").success());
    let original = fs::read(&target).unwrap();
    assert!(!cli("count").success());
    assert_eq!(fs::read(target).unwrap(), original);
    assert_eq!(read(dir.path(), "metrics.csv").len(), 16);
}

#[test]
fn external_table_identity_is_consistent_for_mixed_headers_and_signed_zero() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let a = root.join("train.csv");
    let b = root.join("evaluation.csv");
    let p:Project=serde_json::from_value(json!({"observations":a,"evaluation":b,
        "models":["GLM"],"response":"binary","cv":"user","table_columns":["a","b"],"importance_reps":0})).unwrap();
    let input = |coord: Option<&str>, offset: usize| {
        let mut data = String::from("species,response,fold,a,b");
        if coord.is_some() {
            data.push_str(",longitude,latitude");
        }
        data.push('\n');
        for i in 0..60 {
            data.push_str(&format!(
                "S,{},{},{},{}",
                i % 2,
                1 + i % 3,
                i % 7 + offset,
                i
            ));
            if let Some(v) = coord {
                data.push_str(&format!(",{v},{i}"));
            }
            data.push('\n');
        }
        data
    };
    for (first, second, offset) in [
        (Some("0.0"), Some("-0.0"), 9),
        (Some("180"), Some("-180"), 9),
        (Some("0"), None, 0),
        (None, Some("12"), 0),
    ] {
        fs::write(&a, input(first, 0)).unwrap();
        fs::write(&b, input(second, offset)).unwrap();
        let error = execute(&p, &root.join("leak"))
            .err()
            .expect("overlap not detected")
            .to_string();
        assert!(error.contains("SDMFLOW_EVALUATION_OVERLAP"), "{error}");
        assert!(!root.join("leak").exists());
    }
    fs::write(&a, input(Some("0"), 0)).unwrap();
    fs::write(&b, input(None, 9)).unwrap();
    execute(&p, &root.join("distinct")).unwrap();
}

#[test]
fn missing_tuning_metric_only_disqualifies_that_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("counts.csv");
    let mut data = String::from("species,response,fold,a,b\n");
    for i in 0..150 {
        data.push_str(&format!(
            "qa,{},{},{},{}\n",
            usize::from(i >= 120),
            1 + i % 3,
            i,
            (7 * i) % 13
        ));
    }
    fs::write(&file, data).unwrap();
    for (i, grid) in [vec![0.25, 10000.], vec![10000., 0.25], vec![10000.]]
        .into_iter()
        .enumerate()
    {
        let p:Project=serde_json::from_value(json!({"observations":file,"table_columns":["a","b"],"response":"binary","cv":"user","weights":"uniform","models":["GLM"],"importance_reps":0,"workers":4,"tune":true,"tuning_metric":"FAR","grid":{"GLM":grid}})).unwrap();
        let out = dir.path().join(i.to_string());
        let result = execute(&p, &out);
        if grid.len() == 1 {
            assert!(result.is_err());
            assert!(!out.exists());
            continue;
        }
        result.unwrap();
        let metrics: Value =
            serde_json::from_slice(&fs::read(out.join("metrics.json")).unwrap()).unwrap();
        let folds = metrics["GLM"]["tuning"].as_array().unwrap();
        assert_eq!(folds.len(), 4);
        for fit in folds {
            assert_eq!(fit["chosen"], 0.25);
            let bad = &fit["candidates"][1 - i];
            assert!(bad["error"].as_str().unwrap().contains("FAR"));
            assert!(bad.get("score").is_none());
        }
    }
}
