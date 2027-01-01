//! The reference branch uses the first closest pROC threshold and never
//! substitutes the project's vote for an undefined calibration cutoff.
use sdmflow_desktop::project::{self, Progress, Project};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn read(path: PathBuf) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn fit(root: &Path, only_sre: bool) -> PathBuf {
    let file = root.join("input.csv");
    let mut rows = String::from("species,response,fold,a\n");
    for i in 0..120 {
        let fold = i / 4 % 3 + 1;
        let a = match (fold, i % 4) {
            (3, 0) => -1,
            (3, 3) => 4,
            (_, x) => x,
        };
        let y = if i < 8 { 1 - i % 2 } else { i % 2 };
        rows.push_str(&format!("sp,{y},{fold},{a}\n"));
    }
    fs::write(&file, rows).unwrap();
    let mut config = json!({"observations":file,"table_columns":["a"],"response":"binary","cv":"user","weights":"uniform",
       "workers":1,"ridge":0.0,"sre_quantile":0.025,"models":["GLM","SRE"],"importance_reps":0,"member_source":"folds","em_by":"all",
       "chosen_members":["PA1_RUN3_GLM","PA1_RUN3_SRE"],"selection_dataset":"calibration","binary_metrics":["AUCroc"],
       "ensemble_rules":[
          {"metric":"AUCroc","threshold":0.0,"mode":"reference","method":"EMca"},
          {"metric":"AUCroc","threshold":0.0,"mode":"reference","method":"EMmean"},
          {"metric":"AUCroc","threshold":0.0,"mode":"reference","method":"EMwmean"},
          {"metric":"AUCroc","threshold":0.0,"mode":"absolute","method":"EMmedian"}]});
    if only_sre {
        config["chosen_members"] = json!(["PA1_RUN3_SRE"]);
    }
    let p: Project = serde_json::from_value(config).unwrap();
    let out = root.join("fit");
    project::execute(&p, &out).unwrap();
    out.join("ensembles")
}
fn selected<'a>(v: &'a Value, algo: &str) -> &'a Value {
    v["selection"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["algorithm"] == algo)
        .unwrap()
}
#[test]
fn reference_roc_uses_first_optimum_for_voting_and_replay() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let groups = fit(root, false);
    let dir = groups.join("rule01_AUCroc_EMca/all");
    let info = read(dir.join("members.json"));
    let glm = selected(&info, "GLM");
    assert_eq!(glm["training_cutoff"], 0.338, "{info}");
    assert!((glm["catalog_cutoff"].as_f64().unwrap() - 0.662).abs() < 1e-12);
    assert_eq!(glm["vote_cutoff"], 0.338);
    assert_eq!(info["members"], json!(["PA1_RUN3_GLM"]));
    let sre = selected(&info, "SRE");
    assert_eq!(sre["score"], 0.5);
    assert!(sre["training_cutoff"].is_null());
    assert_eq!(sre["exclusion"], "missing_training_cutoff");
    let thresholds = read(dir.join("projection/thresholds.json"));
    assert_eq!(
        thresholds["members"]["PA1_RUN3_GLM"]["metrics"]["AUCroc"]["cutoff"],
        0.338
    );
    let rows = fs::read_to_string(dir.join("current/predictions.csv")).unwrap();
    let votes: Vec<_> = csv::Reader::from_reader(rows.as_bytes())
        .records()
        .take(4)
        .map(|r| r.unwrap()[2].to_string())
        .collect();
    assert_eq!(votes, ["0", "1", "1", "1"]);
    let replay = root.join("replay");
    project::forecast(
        &dir,
        &[root.join("input.csv")],
        &replay,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(
        rows,
        fs::read_to_string(replay.join("current/predictions.csv")).unwrap()
    );
    let native = read(groups.join("rule04_AUCroc_EMmedian/all/members.json"));
    assert!(
        (selected(&native, "GLM")["training_cutoff"]
            .as_f64()
            .unwrap()
            - 0.662)
            .abs()
            < 1e-12
    );
    assert_eq!(native["vote_cutoffs"], json!([0.5, 0.5]));
}
#[test]
fn missing_roc_cutoff_excludes_only_committee_votes_but_retains_scores_and_weights() {
    let t = tempfile::tempdir().unwrap();
    let groups = fit(t.path(), false);
    for tag in ["rule02_AUCroc_EMmean", "rule03_AUCroc_EMwmean"] {
        let g = groups.join(tag).join("all");
        let meta = read(g.join("members.json"));
        assert_eq!(meta["members"], json!(["PA1_RUN3_GLM", "PA1_RUN3_SRE"]));
        assert_eq!(meta["reference_vote_status"], "missing_training_cutoff");
        assert!(selected(&meta, "SRE")["training_cutoff"].is_null());
        let scores = fs::read_to_string(g.join("reference_scores.csv")).unwrap();
        let cut = if tag.contains("EMmean") {
            "0.669"
        } else {
            "0.338"
        };
        assert!(
            scores.contains(&format!("calibration,80,AUCroc,{cut},0.7,ok")),
            "{scores}"
        );
    }
}
#[test]
fn no_finite_cutoff_leaves_reference_committee_inactive_without_disabling_the_mean() {
    let t = tempfile::tempdir().unwrap();
    let groups = fit(t.path(), true);
    let emca = groups.join("rule01_AUCroc_EMca/all");
    let info = read(emca.join("members.json"));
    assert_eq!(info["active"], false);
    assert!(!emca.join("models.json").exists());
    assert_eq!(
        read(groups.join("rule02_AUCroc_EMmean/all/members.json"))["active"],
        true
    );
}
