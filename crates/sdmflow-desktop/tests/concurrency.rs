use sdmflow_desktop::project::{execute, restore, run_with, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn input(root: &Path) -> Project {
    let obs = root.join("现场数据.csv");
    let mut s = "species,response,fold,var_a,var_b\n".to_owned();
    for i in 0..156 {
        s.push_str(&format!(
            "A,{},{},{},{}\n",
            usize::from((i * 7) % 19 < 9),
            i % 4 + 1,
            i % 19,
            i % 23
        ));
    }
    fs::write(&obs, s).unwrap();
    serde_json::from_value(
        json!({"observations":obs,"response":"binary","cv":"user","table_columns":["var_a","var_b"],
         "weights":"uniform","models":["GLM","CTA","RF","GBM","DNN","SRE"],
         "tree":{"trees":9},"parameters":{"epochs":4},"importance_reps":1,"seed":42,"workers":1}),
    )
    .unwrap()
}
fn json_file(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn compare(a: &Path, b: &Path) {
    let files = json_file(&a.join("artifacts.json"));
    for (key, _) in files.as_object().unwrap() {
        let name = key.rsplit('/').next().unwrap();
        if matches!(
            name,
            "models.json"
                | "predictions.csv"
                | "metrics.json"
                | "samples.csv"
                | "calibration.csv"
                | "evaluations.csv"
                | "curves.csv"
                | "fit_statistics.csv"
                | "model_analysis.csv"
                | "fitted_models.csv"
                | "importance.csv"
                | "permutation.csv"
                | "evaluation_summary.csv"
                | "group_scores.csv"
                | "statistics.html"
                | "importance_summary.csv"
        ) {
            assert!(
                fs::read(a.join(key)).unwrap() == fs::read(b.join(key)).unwrap(),
                "mismatch in {key}"
            );
        }
    }
    assert!(restore(b).unwrap().is_some());
}

#[test]
fn cold_execution_and_replay_are_independent_of_workers() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = input(root);
    let single = root.join("single");
    execute(&p, &single).unwrap();
    let saved = json_file(&single.join("audit.json"));
    assert_eq!(saved["execution"]["worker_limit"], 1);
    let parallel = root.join("separate");
    fs::create_dir(&parallel).unwrap();
    p.workers = 4;
    let fresh = parallel.join("fresh");
    execute(&p, &fresh).unwrap();
    compare(&single, &fresh);
    let audit = json_file(&fresh.join("audit.json"));
    assert_eq!(audit["execution"]["workers_requested"], 4);
    assert_eq!(audit["execution"]["jobs"], 30);
    assert_eq!(audit["reused_folds"], 0);
    assert_eq!(audit["reused_full"], 0);
    let cap = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(4);
    assert_eq!(audit["execution"]["worker_limit"], cap);
    let replay = root.join("replay");
    execute(&p, &replay).unwrap();
    compare(&single, &replay);
    let audit = json_file(&replay.join("audit.json"));
    assert_eq!(audit["reused_folds"], 24);
    assert_eq!(audit["reused_full"], 6);
    let mut loaded = Project::load(&fresh.join("project.json")).unwrap();
    assert_eq!(loaded.workers, 4);
    loaded.workers = 1;
    let backwards = parallel.join("backwards");
    execute(&loaded, &backwards).unwrap();
    assert_eq!(json_file(&backwards.join("audit.json"))["reused_folds"], 24);
    compare(&fresh, &backwards);
}

#[test]
fn tuned_jobs_keep_their_own_choices_and_fold_order() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut p = input(root);
    p.models = vec!["RF".into(), "GLM".into(), "CTA".into()];
    p.tune = true;
    p.member_source = "folds".into();
    p.em_by = "algo".into();
    p.selection_metric = Some("AUCroc".into());
    p.selection_dataset = "validation".into();
    let single = root.join("serial");
    execute(&p, &single).unwrap();
    let dir = root.join("cold");
    fs::create_dir(&dir).unwrap();
    p.workers = 3;
    let parallel = dir.join("three");
    execute(&p, &parallel).unwrap();
    compare(&single, &parallel);
    let report = json_file(&parallel.join("metrics.json"));
    for algo in &p.models {
        let order = report[algo]["tuning"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["holdout"].as_u64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(order, [1, 2, 3, 4, 0]);
        assert!(parallel
            .join("ensembles")
            .join(algo)
            .join("members.json")
            .exists());
    }
}

#[test]
fn worker_limits_and_failed_models_prevent_incomplete_publication() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut p = input(root);
    let output = root.join("invalid");
    for workers in [0, 9, usize::MAX] {
        p.workers = workers;
        assert!(execute(&p, &output)
            .err()
            .unwrap()
            .to_string()
            .contains("SDMFLOW_WORKERS"));
        assert!(!output.exists());
    }
    p.workers = 4;
    p.tree.trees = 0;
    let result = execute(&p, &output).err().unwrap().to_string();
    assert!(
        result.contains("SDMFLOW_INVALID_TREE_PARAMETERS"),
        "{result}"
    );
    assert!(!output.exists());
    assert!(!fs::read_dir(root).unwrap().any(|e| e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".partial-")));
}

#[test]
fn cancellation_is_cooperative_and_completed_folds_can_be_reused() {
    let root = tempfile::tempdir().unwrap();
    let mut p = input(root.path());
    p.workers = 3;
    p.tree.trees = 150;
    p.parameters.epochs = Some(75);
    let output = root.path().join("result");
    let observer = Progress::default();
    let other = observer.clone();
    let job = p.clone();
    let target = output.clone();
    let child = std::thread::spawn(move || {
        run_with(&job, &target, &other)
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !child.is_finished() && std::time::Instant::now() < until {
        if fs::read_dir(root.path().join(".sdmflow-cache"))
            .is_ok_and(|mut d| d.any(|i| i.unwrap().path().join("GLM-1.fold").is_file()))
        {
            observer.cancel();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(child
        .join()
        .unwrap()
        .unwrap_err()
        .contains("SDMFLOW_CANCELLED"));
    assert!(!output.exists());
    p.workers = 2;
    execute(&p, &output).unwrap();
    assert!(
        json_file(&output.join("audit.json"))["reused_folds"]
            .as_u64()
            .unwrap()
            > 0
    );
}

#[test]
fn cli_threads_match_for_floating_point_glm() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = input(root);
    p.models = vec!["GLM".into()];
    p.ridge = 0.;
    let mut raw = String::from("species,response,fold,var_a,var_b\n");
    for i in 1..=622 {
        raw.push_str(&format!(
            "A,{},{},{},{}\n",
            usize::from((i * 41 % 107) < (27 + i % 35)),
            1 + i % 5,
            (i as f64).sin(),
            (i * 37 % 109) as f64 / 117.
        ));
    }
    fs::write(&p.observations, raw).unwrap();
    for count in [1, 2] {
        p.workers = count;
        let w = root.join(count.to_string());
        fs::create_dir(&w).unwrap();
        let cfg = w.join("input.json");
        fs::write(&cfg, serde_json::to_vec(&p).unwrap()).unwrap();
        assert!(
            std::process::Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
                .current_dir(&w)
                .arg("--project")
                .arg(&cfg)
                .arg(w.join("result"))
                .status()
                .unwrap()
                .success()
        );
    }
    compare(&root.join("1/result"), &root.join("2/result"));
}
