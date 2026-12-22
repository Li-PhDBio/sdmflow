use sdmflow_desktop::project::{execute, export_portable, prepare, restore, Progress, Project};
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
        assert!(export_portable(&source, &out, &Progress::default()).is_err());
        assert!(!out.exists());
    }
}
