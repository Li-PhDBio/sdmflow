use crate::{candidates, inputs, workflow};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
fn sealed(base: &Path, values: &[(&str, &str)]) {
    let mut sums = serde_json::Map::new();
    for &(n, data) in values {
        let file = base.join(n);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, data).unwrap();
        sums.insert(n.to_owned(), format!("{:x}", Sha256::digest(data)).into());
    }
    let manifest = serde_json::to_vec(&sums).unwrap();
    fs::write(base.join("artifacts.json"), &manifest).unwrap();
    fs::write(
        base.join("audit.json"),
        json!({"artifacts_sha256":format!("{:x}",Sha256::digest(&manifest))}).to_string(),
    )
    .unwrap();
}
#[test]
fn workflow_export_delivers_only_selected_files_and_binds_checksums() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    sealed(
        root,
        &[
            ("samples.csv", "a\n1\n"),
            ("current/GLM.tif", "hidden"),
            ("variable_selection.csv", "a\n1\n"),
        ],
    );
    let path = workflow::RunFiles::open(root).unwrap();
    let data = workflow::stage_file(&path, root, "screening", "abc").unwrap();
    let mut zip = zip::ZipArchive::new(data).unwrap();
    assert!(zip.by_name("variable_selection.csv").is_ok());
    assert!(zip.by_name("stage-manifest.json").is_ok());
    assert!(zip.by_name("current/GLM.tif").is_err());
    assert!(workflow::stage_file(&path, root, "../", "abc").is_err());
    fs::write(root.join("variable_selection.csv"), "a\n2\n").unwrap();
    assert!(workflow::stage_file(&path, root, "screening", "abc").is_err());
}
#[test]
fn workflow_candidate_comparison_keeps_rejected_and_original_choice() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let doc = json!({"MAXNET":{"tuning":[{"metric":"AUCroc","holdout":0,"chosen":{"maxnet_penalty":2},
    "selection":{"winner_id":2,"order":["or10","auc"],"holdout":0},
    "candidates":[
        {"id":1,"value":{"maxnet_penalty":1},"auc":0.92,"eligible":false,"selected":false,"exclusion":"or10_limit"},
        {"id":2,"value":{"maxnet_penalty":2},"auc":0.87,"rank":1,"eligible":true,"selected":true,"aicc":34.1,"delta_aicc":0.0,"aic_weight":0.8}
    ]}]}});
    sealed(root, &[("metrics.json", &doc.to_string())]);
    let result = candidates::catalog(root).unwrap();
    let fold = &result["folds"][0];
    assert_eq!(fold["winner"], 2);
    assert_eq!(fold["rows"][0]["eligible"], false);
    assert_eq!(fold["rows"][1]["parameters"]["maxnet_penalty"], 2);
    assert_eq!(fold["rows"][1]["weight"], 0.8);
    fs::write(root.join("metrics.json"), "{}").unwrap();
    assert!(candidates::catalog(root).is_err());
}
#[test]
fn workflow_editor_is_bounded_and_does_not_modify_model_settings() {
    let a =
        json!({"name":"研究","project":{},"editor":{"method":"polygon","shortlist":{"ids":[2,3]}}});
    let dto: inputs::Save = serde_json::from_value(a).unwrap();
    let saved = inputs::saved_record(dto, "76").unwrap();
    assert_eq!(saved["editor"]["shortlist"]["ids"], json!([2, 3]));
    assert!(saved["project"].get("editor").is_none());
    let dto: inputs::Save = serde_json::from_value(json!({"name":"旧版","project":{}})).unwrap();
    assert!(
        inputs::saved_record(dto, "77")
            .unwrap()
            .get("editor")
            .is_none()
    );
    for invalid in [json!(true), json!({"points":"x".repeat(1_048_576)})] {
        let dto: inputs::Save =
            serde_json::from_value(json!({"name":"bad","project":{},"editor":invalid})).unwrap();
        assert!(inputs::saved_record(dto, "88").is_err());
    }
}
