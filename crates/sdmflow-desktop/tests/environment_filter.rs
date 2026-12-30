use sdmflow_desktop::project::{prepare, Progress, Project};
use serde_json::{json, Value};
use std::fs;
#[test]
fn same_environment_keeps_first_presence_only_and_writes_reason() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("occ.csv");
    let input="species,response,a,b\nX,1,-0.1,4\nX,1,-0.9,7\nX,1,0,4\nX,1,1,4\nX,1,0.4,6\nX,1,2.1,8\nX,0,-0.8,2\nX,0,-0.7,4\nX,0,1.1,4\nX,0,2.1,4\n";
    fs::write(&path, input).unwrap();
    let mut config = json!({"observations":path,"response":"binary","table_columns":["a","b"],"models":["GLM"],"cv":"kfold","folds":2,"env_filter":[{"variable":"a","width":1}]});
    let p: Project = serde_json::from_value(config.clone()).unwrap();
    let out = temp.path().join("check");
    let q = prepare(&p, &out, &Progress::default()).unwrap();
    assert_eq!((q.presences, q.records), (4, 8));
    let info: Value =
        serde_json::from_slice(&fs::read(out.join("preparation.json")).unwrap()).unwrap();
    let drops = info["jobs"][0]["excluded"].as_array().unwrap();
    assert!(drops.contains(&json!([3, "environment_bin"])));
    assert!(drops.contains(&json!([6, "environment_bin"])));
    assert_eq!(fs::read_to_string(&path).unwrap(), input);
    config["env_filter"][0]["width"] = json!(0);
    let invalid = serde_json::from_value(config).unwrap();
    assert!(
        prepare(&invalid, &temp.path().join("bad"), &Progress::default())
            .unwrap_err()
            .to_string()
            .contains("SDMFLOW_ENV_BIN")
    )
}
