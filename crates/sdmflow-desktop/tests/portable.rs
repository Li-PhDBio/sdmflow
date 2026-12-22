use sdmflow_desktop::project::{
    execute, export_portable, prepare, recover_portable, restore, Progress, Project,
};
use serde_json::json;
use std::fs;

#[test]
fn move_portable_and_fit_without_originals() {
    for mode in ["single", "batch", "prepared"] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let csv = root.join("样本.csv");
        let mut rows = String::from("species,response,fold,a,b\n");
        for i in 0..90 {
            rows.push_str(&format!(
                "S,{},{},{},{}\n",
                i % 2,
                1 + i % 3,
                i % 19,
                i % 11
            ));
        }
        fs::write(&csv, &rows).unwrap();
        let mut p: Project =
            serde_json::from_value(json!({"observations":csv,"response":"binary","cv":"user",
            "models":["GLM"],"table_columns":["a","b"],"importance_reps":0}))
            .unwrap();
        if mode == "batch" {
            p.cv = "kfold".into();
            p.cv_repetitions = 2;
        }
        let source = root.join("source");
        if mode == "prepared" {
            prepare(&p, &source, &Progress::default()).unwrap();
        } else {
            execute(&p, &source).unwrap();
        }
        fs::write(source.join("private.txt"), "unrelated").unwrap();
        let out = root.join("package");
        export_portable(&source, &out, &Progress::default()).unwrap();
        assert!(!out.join("private.txt").exists());
        assert!(export_portable(&source, &out, &Progress::default()).is_err());
        let moved = root.join("迁移 位置");
        fs::rename(&out, &moved).unwrap();
        fs::rename(&csv, root.join("archived.csv")).unwrap();
        let original_project = fs::read(source.join("project.json")).unwrap();
        let original_index = fs::read(source.join("artifacts.json")).unwrap();
        let recovered = root.join("恢复副本");
        let backup = root.join("archived.csv");
        let wrong = root.join("other.csv");
        fs::write(&wrong, "incorrect").unwrap();
        assert!(
            recover_portable(&source, &recovered, &Progress::default(), |_| vec![
                wrong.clone()
            ])
            .is_err()
        );
        assert!(!recovered.exists());
        let mut calls = 0;
        recover_portable(&source, &recovered, &Progress::default(), |path| {
            calls += 1;
            assert_eq!(path, &csv);
            vec![wrong.clone(), backup.clone()]
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert!(restore(&recovered).unwrap().is_some());
        let recovered_project =
            Project::load_for_preparation(&recovered.join("project.json")).unwrap();
        assert_eq!(recovered_project.observations.file_name(), csv.file_name());
        assert_eq!(
            fs::read_to_string(recovered_project.observations).unwrap(),
            rows
        );
        assert_eq!(
            fs::read(source.join("project.json")).unwrap(),
            original_project
        );
        assert_eq!(
            fs::read(source.join("artifacts.json")).unwrap(),
            original_index
        );
        assert!(!csv.exists());
        assert!(!recovered.join("private.txt").exists());
        assert!(restore(&moved).unwrap().is_some());
        let copy = Project::load(&moved.join("project.json")).unwrap();
        assert!(copy.observations.starts_with(&moved));
        assert_eq!(fs::read_to_string(&copy.observations).unwrap(), rows);
        let replay = root.join("replay");
        execute(&copy, &replay).unwrap();
        if mode != "prepared" {
            let name = if mode == "batch" {
                "PA1_RUN2/samples.csv"
            } else {
                "samples.csv"
            };
            assert_eq!(
                fs::read(source.join(name)).unwrap(),
                fs::read(replay.join(name)).unwrap()
            );
        }
        let again = root.join("again");
        export_portable(&moved, &again, &Progress::default()).unwrap();
        assert!(restore(&again).unwrap().is_some());
        if mode == "single" {
            let target = root.join("forecast");
            sdmflow_desktop::project::forecast(
                &moved,
                &[copy.observations.clone()],
                &target,
                &Progress::default(),
            )
            .unwrap();
            assert_eq!(
                fs::read(target.join("current/predictions.csv")).unwrap(),
                fs::read(source.join("current/predictions.csv")).unwrap()
            );
        }
        fs::write(&copy.observations, "changed").unwrap();
        assert!(restore(&moved).is_err());
        assert!(Project::load(&moved.join("project.json")).is_err());
        let repair = root.join("repair");
        let abort = Progress::default();
        assert!(recover_portable(&moved, &repair, &abort, |_| {
            abort.cancel();
            vec![backup.clone()]
        })
        .is_err());
        assert!(!repair.exists());
        recover_portable(&moved, &repair, &Progress::default(), |_| {
            vec![backup.clone()]
        })
        .unwrap();
        assert!(restore(&repair).unwrap().is_some());
        assert_eq!(fs::read_to_string(&copy.observations).unwrap(), "changed");
        assert_eq!(
            fs::read(repair.join("artifacts.json")).unwrap(),
            fs::read(moved.join("artifacts.json")).unwrap()
        );
        let bad = root.join("tamper");
        fs::write(moved.join("project.json"), "{}").unwrap();
        assert!(
            recover_portable(&moved, &bad, &Progress::default(), |_| vec![backup.clone()]).is_err()
        );
        assert!(!bad.exists());
        assert!(export_portable(&source, &out, &Progress::default()).is_err());
        assert!(!out.exists());
    }
}

#[test]
fn relink_independent_inputs_and_keep_original_results_immutable() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let input = root.join("input");
    fs::create_dir(&input).unwrap();
    let observations = input.join("训练.csv");
    let evaluation = input.join("验证.csv");
    for (index, file) in [&observations, &evaluation].into_iter().enumerate() {
        let mut rows = "species,response,a,b\n".to_owned();
        for i in 0..90 {
            rows.push_str(&format!("S,{},{},{}\n", i % 2, i % 7 + index * 10, i % 13));
        }
        fs::write(file, rows).unwrap();
    }
    let p:Project=serde_json::from_value(json!({"observations":observations,"evaluation":evaluation,
        "response":"binary","models":["GLM"],"table_columns":["a","b"],"importance_reps":0,"folds":3})).unwrap();
    let source = root.join("fit");
    execute(&p, &source).unwrap();
    let backup = root.join("backup");
    fs::rename(&input, &backup).unwrap();
    let mut requests = vec![];
    let out = root.join("new");
    recover_portable(&source, &out, &Progress::default(), |path| {
        requests.push(path.to_owned());
        vec![backup.join(path.file_name().unwrap())]
    })
    .unwrap();
    assert_eq!(requests, [observations, evaluation]);
    let copy = Project::load(&out.join("project.json")).unwrap();
    execute(&copy, &root.join("refit")).unwrap();
    for name in ["external.csv", "external_metrics.json", "samples.csv"] {
        assert_eq!(
            fs::read(source.join(name)).unwrap(),
            fs::read(root.join("refit").join(name)).unwrap()
        );
    }
    let nested = source.join("not-allowed");
    assert!(
        recover_portable(&source, &nested, &Progress::default(), |_| panic!(
            "nested target"
        ))
        .is_err()
    );
    assert!(!nested.exists());
}
