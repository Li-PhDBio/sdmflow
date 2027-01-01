//! The candidate grid is conditional on one PA and one outer training set.
use sdmflow_desktop::project::{evaluate_folds, run_with, Progress, Project};
use sdmflow_engine::options::{MaxentTuning, Parameters};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn config(d: &Path, changed: bool) -> Project {
    let file = d.join(format!("input-{changed}.csv"));
    let mut text = "species,lon,lat,presence,a,b,fold,inside\n".to_string();
    for i in 0..168 {
        let lon = 100.5 + (i % 14) as f64 * 0.5;
        let lat = 24.25 - (i / 14) as f64 * 0.5;
        let a = ((i * 31 % 173) as f64 - 86.) / 10.;
        let b = ((i * 71 % 179) as f64 - 90.) / 10.;
        let fold = i % 3 + 1;
        let y = u8::from((a > 1. && b < 3. && i % 3 != 0) || i % 7 == 0);
        let (y, b) = if changed && fold == 1 {
            (1 - y, b + 0.75)
        } else {
            (y, b)
        };
        text.push_str(&format!(
            "Test,{lon},{lat},{y},{a},{b},{fold},{}\n",
            i % 4 + 1
        ));
    }
    fs::write(&file, text).unwrap();
    serde_json::from_value(json!({"observations":file,"response":"binary","table_columns":["a","b"],"models":["MAXENT"],"weights":"uniform","seed":42,"workers":1,"cv":"user","folds":3,"importance_reps":0,
 "parameters":{"maxent_tuning":{"algorithm":"maxnet","fc":["L","LQ"],"rm":[0.5,1],"partitions":"randomkfold","kfolds":3,"metric_eval":"auc.val.avg"}}})).unwrap()
}

fn doc(f: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(f).unwrap()).unwrap()
}

#[test]
fn explicit_maxent_options_and_budgets_are_checked_before_java_launch() {
    let default = MaxentTuning::default();
    assert_eq!(default.algorithm, "maxnet");
    assert_eq!(default.fc, ["L"]);
    assert_eq!(default.rm, [0.5, 1.0]);
    assert_eq!(default.kfolds, 10);
    assert_eq!(default.metric_eval, "auc.val.avg");
    assert!(serde_json::to_value(Parameters::default())
        .unwrap()
        .get("maxent_tuning")
        .is_none());
    for invalid in [
        json!({"algorithm":"bioclim"}),
        json!({"metric_eval":"TSS"}),
        json!({"rm":[0]}),
        json!({"rm":[1,1]}),
        json!({"fc":["LQPH"]}),
        json!({"fc":["L","Q","H","P","T"],"rm":[1,2,3,4]}),
        json!({"partitions":"none"}),
        json!({"partitions":"user"}),
        json!({"partitions":"testing"}),
    ] {
        let profile: MaxentTuning = serde_json::from_value(invalid).unwrap();
        assert!(profile.validate().is_err(), "{profile:?}");
    }
}

#[test]
#[ignore = "requires pinned Maxent runtime beside executable"]
fn enmeval_selects_environment_only_and_refits_the_jar_for_each_outer_fold() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let p = config(d, false);
    let out = d.join("ordinary");
    run_with(&p, &out, &Progress::default()).unwrap();
    let full = doc(out.join("maxent_tuning/RUN0/selection.json"));
    // Independent ENMeval 2.0.6 SWD run: names lon, lat, a, b; no coordinate predictor.
    assert_eq!(full["winner_id"], 3);
    assert_eq!(full["fc"], "LQ");
    assert_eq!(full["rm"], 0.5);
    assert!((full["score"].as_f64().unwrap() - 0.718259334385095).abs() < 1e-10);
    for fold in 0..=3 {
        let dir = out.join(format!("maxent_tuning/RUN{fold}"));
        let n = if fold == 0 { 168 } else { 112 };
        let info = doc(dir.join("selection.json"));
        assert_eq!(info["n_train"], n);
        let table = csv::Reader::from_path(dir.join("inner_groups.csv")).unwrap();
        let groups: Vec<_> = table.into_records().map(Result::unwrap).collect();
        assert_eq!(groups.len(), n);
        for row in groups {
            let i = row[1].parse::<usize>().unwrap() - 2;
            assert!(fold == 0 || i % 3 + 1 != fold);
        }
        let mut trials = csv::Reader::from_path(dir.join("candidates.csv")).unwrap();
        assert_eq!(trials.records().count(), 4);
        let archive = if fold == 0 {
            out.clone()
        } else {
            out.join(format!("folds/RUN{fold}/MAXENT"))
        };
        let model = doc(archive.join("models.json"));
        assert_eq!(model["fits"][0]["kind"], "Maxent");
        assert_eq!(model["variables"], json!(["a", "b"]));
    }
    let b = d.join("perturbed");
    evaluate_folds(&config(d, true), &b, &Progress::default()).unwrap();
    for name in [
        "maxent_tuning/RUN1/selection.json",
        "maxent_tuning/RUN1/inner_groups.csv",
        "maxent_tuning/RUN1/candidates.csv",
        "maxent_tuning/RUN1/folds.csv",
        "folds/RUN1/MAXENT/models.json",
    ] {
        assert_eq!(
            fs::read(out.join(name)).unwrap(),
            fs::read(b.join(name)).unwrap(),
            "{name}"
        );
    }
    assert!(!b.join("maxent_tuning/RUN0").exists());
}

#[test]
fn maxnet_scoring_still_requires_the_local_java_refit_runtime() {
    if sdmflow_desktop::maxent_runner::installed() {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let p = config(d.path(), false);
    let out = d.path().join("missing");
    let error = run_with(&p, &out, &Progress::default())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("MAXENT") || error.contains("Maxent"),
        "{error}"
    );
    assert!(!out.exists());
}
