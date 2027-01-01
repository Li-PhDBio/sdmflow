use sdmflow_desktop::project::{run_with, Progress, Project};
use serde_json::json;

#[test]
fn maxent_inner_configuration_is_not_silently_ignored_by_other_models() {
    let d = tempfile::tempdir().unwrap();
    for (i, (key, value)) in [
        ("models", json!(["GLM"])),
        ("weights", json!("user")),
        ("prevalence", json!(0.2)),
        ("tune", json!(true)),
        ("response", json!("count")),
        ("weights", json!("balanced")),
        ("grid", json!({"MAXENT":[1.]})),
    ]
    .into_iter()
    .enumerate()
    {
        let mut doc = json!({"models":["MAXENT"],"response":"binary","table_columns":["bio1","bio12"],
            "observations":"absent.csv","weights":"uniform","parameters":{"maxent_tuning":{}}});
        doc[key] = value;
        let p: Project = serde_json::from_value(doc).unwrap();
        let msg = run_with(&p, &d.path().join(format!("bad{i}")), &Progress::default())
            .unwrap_err()
            .to_string();
        assert!(msg.contains("SDMFLOW_MAXENT_INNER"), "{key} {msg}");
    }
}
