use sdmflow_desktop::project::{execute, Project};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn project(root: &Path) -> Project {
    let data = root.join("sites.csv");
    let mut s = String::from("species,response,lon,lat,variable,habitat,priority\n");
    for i in 0..120 {
        s.push_str(&format!(
            "test,{},14.{i:03},22,{},{},{}\n",
            if i < 27 { "1" } else { "NA" },
            (i * 7) % 53,
            if i < 27 { 1 } else { 1 + i % 3 },
            i == 86 || i == 85
        ));
    }
    fs::write(&data, s).unwrap();
    serde_json::from_value(json!({"observations":data,"response":"presence","table_columns":["variable","habitat"],
        "categorical":["habitat"],"factor_priority":["priority"],"models":["GLM"],"folds":3,"background":8,
        "reference_sampling":true,"background_sizes":[8,11,8],"pa_repetitions":3,"importance_reps":0})).unwrap()
}

fn read(path: &Path) -> Vec<csv::StringRecord> {
    csv::Reader::from_path(path)
        .unwrap()
        .records()
        .map(Result::unwrap)
        .collect()
}
#[test]
fn variable_sizes_reserve_factor_levels_and_replay_one_replicate() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = project(root);
    let out = root.join("result");
    execute(&p, &out).unwrap();
    for (rep, n) in [8, 11, 8].into_iter().enumerate() {
        let run = out.join(format!("PA{}_RUN1", rep + 1));
        let data = read(&run.join("samples.csv"));
        assert_eq!(data.len(), 27 + n);
        for id in [87, 88] {
            assert!(data.iter().any(|r| r[1].parse::<usize>().unwrap() == id));
        }
        for fold in 1..=3 {
            for level in 1..=3 {
                assert!(data.iter().any(|r| r[5].parse::<usize>().unwrap() != fold
                    && r[7].parse::<f64>().unwrap() == level as f64));
            }
        }
        let saved = Project::load(&run.join("project.json")).unwrap();
        let dest = root.join(format!("again{rep}"));
        execute(&saved, &dest).unwrap();
        assert_eq!(data, read(&dest.join("samples.csv")));
        let audit: Value =
            serde_json::from_slice(&fs::read(run.join("audit.json")).unwrap()).unwrap();
        assert_eq!(audit["requested_background"], n);
        assert!(run.join("background.csv").is_file());
    }
    let joined = read(&out.join("pa_table.csv"));
    assert!(joined.len() > 38);
    for (j, n) in [8, 11, 8].into_iter().enumerate() {
        assert_eq!(joined.iter().filter(|v| &v[5 + j] == "1").count(), 27 + n);
    }
}

#[test]
fn invalid_masks_and_insufficient_level_budget_fail_before_output() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = project(root);
    for (key, value) in [
        ("factor_priority", json!(["missing"])),
        ("factor_priority", json!(["response"])),
        ("background_sizes", json!([1, 1, 1])),
        ("background_sizes", json!([4, 5])),
        ("aggregation", json!(2)),
        ("pa_seed", json!(4294967296u64)),
    ] {
        let mut settings = serde_json::to_value(&p).unwrap();
        settings[key] = value;
        let altered: Project = serde_json::from_value(settings).unwrap();
        let dest = root.join("invalid");
        assert!(execute(&altered, &dest).is_err(), "{key}");
        assert!(!dest.exists());
    }
}

#[test]
fn candidate_rows_with_true_absences_are_not_reinterpreted() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = project(root);
    let data = fs::read_to_string(&p.observations).unwrap();
    fs::write(&p.observations, data.replacen(",NA,", ",0,", 1)).unwrap();
    assert!(execute(&p, &root.join("invalid")).is_err());
}

#[test]
fn preparation_exports_membership_and_masks_without_fabricating_models() {
    use sdmflow_desktop::project::{prepare, Progress};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut p = project(root);
    p.models.clear();
    let out = root.join("prepare");
    let metadata = prepare(&p, &out, &Progress::default()).unwrap();
    assert!(metadata.validation_ready);
    assert_eq!(metadata.jobs, 3);
    assert!(out.join("pa_table.csv").is_file());
    assert!(!out.join("models.json").exists());
    assert!(!out.join("audit.json").exists());
    assert!(sdmflow_desktop::project::restore(&out).unwrap().is_some());
    assert!(Project::load_for_preparation(&out.join("project.json")).is_ok());
    assert!(execute(&p, &root.join("forbidden")).is_err());
    p.models = vec!["GLM".into()];
    let model = root.join("trained");
    execute(&p, &model).unwrap();
    let prepared = read(&out.join("PA2_RUN1/samples.csv"));
    let trained = read(&model.join("PA2_RUN1/samples.csv"));
    for (i, row) in prepared.iter().enumerate() {
        assert_eq!(
            row.iter().collect::<Vec<_>>(),
            trained[i].iter().take(row.len()).collect::<Vec<_>>()
        );
    }
    let inputs = fs::read(&p.observations).unwrap();
    assert!(prepare(&p, &out, &Progress::default()).is_err());
    assert_eq!(fs::read(&p.observations).unwrap(), inputs);
    fs::write(out.join("PA2_RUN1/calibration.csv"), "tampered").unwrap();
    assert!(sdmflow_desktop::project::restore(&out).is_err());
}
#[test]
fn invalid_spatial_fold_can_be_reviewed_but_cannot_be_used_to_train() {
    use sdmflow_desktop::project::{prepare, Progress};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let table = root.join("data.csv");
    fs::write(
        &table,
        "species,response,fold,x\nsp,0,1,0\nsp,0,1,1\nsp,1,2,2\nsp,1,2,3\n",
    )
    .unwrap();
    let p:Project=serde_json::from_value(json!({"observations":table,"response":"binary","cv":"user","models":["GLM"],"table_columns":["x"]})).unwrap();
    let out = root.join("raw");
    let state = prepare(&p, &out, &Progress::default()).unwrap();
    assert!(!state.validation_ready);
    assert_eq!(read(&out.join("calibration.csv")).len(), 4);
    let report = fs::read_to_string(out.join("report.html")).unwrap();
    assert!(report.contains("缺少") && report.contains("未训练"));
    assert!(execute(&p, &root.join("blocked")).is_err());
    assert!(!root.join("blocked").exists());
}

#[test]
fn grouped_models_follow_the_declared_pa_subsets() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = project(root);
    p.categorical.clear();
    p.factor_priority.clear();
    p.table_columns = vec!["variable".into()];
    p.models = vec!["GLM".into(), "SRE".into()];
    p.models_pa.insert("GLM".into(), vec![1, 3]);
    p.models_pa.insert("SRE".into(), vec![1, 2]);
    p.background_sizes = vec![35, 34, 33];
    p.em_by = "algo".into();
    let out = root.join("assigned");
    execute(&p, &out).unwrap();
    let load =
        |s: &str| -> Value { serde_json::from_slice(&fs::read(out.join(s)).unwrap()).unwrap() };
    assert_eq!(load("PA1_RUN1/models.json")["names"], json!(["GLM", "SRE"]));
    assert_eq!(load("PA2_RUN1/models.json")["names"], json!(["SRE"]));
    assert_eq!(load("PA3_RUN1/models.json")["names"], json!(["GLM"]));
    assert_eq!(
        load("ensembles/GLM/members.json")["members"],
        json!(["PA1_RUN1_GLM", "PA3_RUN1_GLM"])
    );
    assert_eq!(
        load("ensembles/SRE/members.json")["members"],
        json!(["PA1_RUN1_SRE", "PA2_RUN1_SRE"])
    );
    for invalid in [vec![], vec![0], vec![3, 3], vec![1, 4], vec![1]] {
        p.models_pa.insert("GLM".into(), invalid);
        assert!(execute(&p, &root.join("invalid")).is_err());
    }
}

#[test]
fn repeated_masks_join_by_id_and_do_not_turn_nonmembers_into_training_rows() {
    use sdmflow_desktop::project::{prepare, Progress};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = project(root);
    p.cv_repetitions = 2;
    p.background_sizes = vec![34, 35, 34];
    p.models = vec!["GLM".into()];
    let out = root.join("joined");
    execute(&p, &out).unwrap();
    let checked = root.join("before");
    prepare(&p, &checked, &Progress::default()).unwrap();
    for file in ["pa_table.csv", "calibration.csv"] {
        assert_eq!(
            fs::read(out.join(file)).unwrap(),
            fs::read(checked.join(file)).unwrap()
        );
    }
    let mut reader = csv::Reader::from_path(out.join("calibration.csv")).unwrap();
    let fields = reader.headers().unwrap().clone();
    assert_eq!(fields.len(), 2 + 3 * 7);
    let records = reader.records().map(Result::unwrap).collect::<Vec<_>>();
    let membership = read(&out.join("pa_table.csv"));
    assert_eq!(records.len(), membership.len());
    for (mask, row) in records.iter().zip(&membership) {
        assert_eq!(&mask[0], &row[0]);
        for pa in 0..3 {
            for j in 0..7 {
                let index = 2 + pa * 7 + j;
                if &row[pa + 5] == "0" {
                    assert_eq!(&mask[index], "NA");
                } else if j == 6 {
                    assert_eq!(&mask[index], "TRUE");
                } else {
                    assert!(matches!(&mask[index], "TRUE" | "FALSE"));
                }
            }
        }
    }
    let html = fs::read_to_string(out.join("report.html")).unwrap();
    assert!(html.contains("PA3_RUN2/report.html") && html.contains("calibration.csv"));
    assert!(read(&out.join("summary.csv")).len() >= 6);
}
