use sdmflow_desktop::project::{execute, prepare, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn config(root: &Path, disturb: bool) -> Project {
    let path = root.join(if disturb { "other.csv" } else { "base.csv" });
    let mut text = String::from("species,response,fold,a,b,c,flat\n");
    for i in 0..96 {
        let fold = i % 3 + 1;
        let a = i % 19;
        let b = if disturb && fold == 1 {
            i % 7
        } else {
            2 * a + 11
        };
        text.push_str(&format!(
            "test,{},{fold},{a},{b},{},1\n",
            i % 2,
            (i * 7) % 23
        ));
    }
    fs::write(&path, text).unwrap();
    serde_json::from_value(json!({"observations":path,"table_columns":["a","b","c","flat"],"models":["GLM"],"weights":"uniform","response":"binary","cv":"user","importance_reps":0,
        "screen":{"max_correlation":0.9,"max_vif":5.0,"protect":["a"]}})).unwrap()
}
fn read(root: &Path, f: &str) -> Value {
    serde_json::from_slice(&fs::read(root.join(f)).unwrap()).unwrap()
}

#[test]
fn screening_is_training_only_and_replays_with_original_variable_order() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let mut states = vec![];
    for (job, perturb) in [("normal", false), ("perturbed", true)] {
        let p = config(dir, perturb);
        let out = dir.join(job);
        let check = dir.join(format!("{job}-pre"));
        prepare(&p, &check, &Progress::default()).unwrap();
        let before = read(&check, "variable_selection.json");
        execute(&p, &out).unwrap();
        let m = read(&out, "metrics.json");
        let s = &m["GLM"]["folds"][0]["variable_selection"];
        assert_eq!(s["retained"], json!(["a", "c"]));
        assert_eq!(s["n_train"], 64);
        assert_eq!(s["removed"][0]["reason"], "constant");
        assert_eq!(s["removed"][1]["reason"], "correlation");
        assert_eq!(before["RUN1"], *s);
        assert!(out.join("variable_selection.csv").is_file());
        let sample = fs::read_to_string(out.join("samples.csv")).unwrap();
        assert!(sample.lines().next().unwrap().contains("var_b"));
        states.push(s.clone());
    }
    assert_eq!(states[0], states[1]);
}

#[test]
fn impossible_protection_fails_without_publishing() {
    let t = tempfile::tempdir().unwrap();
    let p = config(t.path(), false);
    let mut v = serde_json::to_value(p).unwrap();
    v["screen"]["protect"] = json!(["a", "b"]);
    let p: Project = serde_json::from_value(v).unwrap();
    let out = t.path().join("rejected");
    assert!(execute(&p, &out)
        .unwrap_err()
        .to_string()
        .contains("SDMFLOW_SCREEN_PROTECTED"));
    assert!(!out.exists());
}
fn rows(path: impl AsRef<Path>) -> Vec<csv::StringRecord> {
    csv::Reader::from_path(path)
        .unwrap()
        .records()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn vif_only_fits_a_nonpairwise_dependency_and_reloads_in_a_new_column_order() {
    use sdmflow_desktop::project::forecast;
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let input = d.join("environment.csv");
    let mut train = String::from("species,response,fold,x,sum,y\n");
    let mut replay = String::from("sum,y,x\n");
    for i in 0..96 {
        let j = i / 3;
        let x = if j % 2 == 0 { -1 } else { 1 };
        let y = if (j / 2) % 2 == 0 { -1 } else { 1 };
        let response = usize::from((x > 0) != (j / 4 == 0));
        train.push_str(&format!(
            "sample,{response},{},{x},{},{y}\n",
            1 + i % 3,
            x + y
        ));
        replay.push_str(&format!("{},{y},{x}\n", 1000 + i));
    }
    fs::write(&input, train).unwrap();
    let p: Project = serde_json::from_value(json!({
        "observations":input,"table_columns":["x","sum","y"],"models":["GLM","CTA"],
        "weights":"uniform","response":"binary","cv":"user","importance_reps":0,
        "scale_models":true,"screen":{"max_vif":5.0,"protect":["x","y"]}
    }))
    .unwrap();
    let dir = d.join("models");
    execute(&p, &dir).unwrap();
    let ledger = read(&dir, "variable_selection.json");
    for run in ["allRun", "RUN1", "RUN2", "RUN3"] {
        assert_eq!(ledger[run]["retained"], json!(["x", "y"]));
        assert_eq!(ledger[run]["indices"], json!([0, 2]));
        assert_eq!(ledger[run]["removed"][0]["variable"], "sum");
        assert_eq!(ledger[run]["removed"][0]["reason"], "singular");
    }
    let original = rows(dir.join("current/predictions.csv"));
    assert!(original.iter().any(|r| r[1] != original[0][1]));
    fs::rename(&input, d.join("away.csv")).unwrap();
    let table = d.join("new-table.csv");
    fs::write(&table, replay).unwrap();
    let next = d.join("reload");
    forecast(
        &dir,
        std::slice::from_ref(&table),
        &next,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(original, rows(next.join("current/predictions.csv")));
    for algo in ["GLM", "CTA"] {
        let source = dir.join("folds/RUN1").join(algo);
        let out = d.join(algo);
        forecast(
            &source,
            std::slice::from_ref(&table),
            &out,
            &Progress::default(),
        )
        .unwrap();
        let reference = rows(source.join("predictions.csv"));
        let predictions = rows(out.join("current/predictions.csv"));
        assert_eq!(reference.len(), 96);
        assert_eq!(reference.len(), predictions.len());
        for (a, b) in reference.iter().zip(predictions) {
            assert_eq!(a.get(4), b.get(1));
        }
    }
}

#[test]
fn held_labels_and_external_predictors_cannot_change_a_training_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut states = Vec::new();
    for (name, change_eval, change_fold) in [
        ("baseline", false, false),
        ("external", true, false),
        ("held", false, true),
    ] {
        let mut p = config(d, change_fold);
        if change_fold {
            let mut changed = String::from("species,response,fold,a,b,c,flat\n");
            for row in rows(&p.observations) {
                let mut fields = row.iter().map(str::to_owned).collect::<Vec<_>>();
                if fields[2] == "1" {
                    fields[1] = if fields[1] == "1" {
                        "0".into()
                    } else {
                        "1".into()
                    };
                }
                changed.push_str(&fields.join(","));
                changed.push('\n');
            }
            fs::write(&p.observations, changed).unwrap();
        }
        let mut external = String::from("species,response,a,b,c,flat\n");
        for i in 0..20 {
            let b = if change_eval { i % 7 } else { 2 * i + 11 };
            let flat = if change_eval { i * 27 } else { 1 };
            external.push_str(&format!(
                "test,{},{},{b},{},{flat}\n",
                i % 2,
                1000 + i,
                i % 13
            ));
        }
        let eval = d.join(format!("{name}-external.csv"));
        fs::write(&eval, external).unwrap();
        p.evaluation = Some(eval);
        let out = d.join(name);
        execute(&p, &out).unwrap();
        let fit = fs::read(out.join("folds/RUN1/GLM/models.json")).unwrap();
        let selection = read(&out, "variable_selection.json");
        let original = fs::read(out.join("models.json")).unwrap();
        states.push((fit, selection, original));
    }
    assert_eq!(states[0], states[1]);
    assert_eq!(states[0].0, states[2].0);
    assert_eq!(states[0].1["RUN1"], states[2].1["RUN1"]);
    assert_ne!(states[0].1["allRun"], states[2].1["allRun"]);
    assert_ne!(states[0].2, states[2].2);
}
