use sdmflow_desktop::{
    example,
    project::{execute, Project},
};
use serde_json::Value;
use std::fs;

#[test]
fn presentation_and_scenario_changes_reuse_verified_fits_only() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let data = root.join("example");
    example::export(&data).unwrap();
    let mut p = Project::load(&data.join("project.json")).unwrap();
    let run = |plan: &Project, id: &str| {
        let out = root.join(id);
        execute(plan, &out).unwrap();
        let audit: Value =
            serde_json::from_slice(&fs::read(out.join("audit.json")).unwrap()).unwrap();
        (
            audit["reused_folds"].as_u64().unwrap(),
            audit["reused_full"].as_u64().unwrap(),
        )
    };
    assert_eq!(run(&p, "cold"), (0, 0));
    p.binary_metrics.push("TSS".into());
    assert_eq!(run(&p, "binary"), (10, 2));
    assert!(root.join("binary/current/binary_TSS.tif").is_file());
    p.scenarios.insert("copy".into(), p.layers.clone());
    p.odmap.insert(1, "新的图件说明".to_owned());
    assert_eq!(run(&p, "projection"), (10, 2));
    assert!(root.join("projection/copy/probability.tif").is_file());
    p.seed += 1;
    assert_eq!(run(&p, "changed"), (0, 0));
}
