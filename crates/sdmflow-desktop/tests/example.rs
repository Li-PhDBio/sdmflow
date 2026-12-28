use sdmflow_desktop::project::{execute, forecast, restore, Progress, Project};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn unpack(out: &Path) -> bool {
    Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
        .arg("--example")
        .arg(out)
        .current_dir(out.parent().unwrap())
        .status()
        .unwrap()
        .success()
}
fn json(dir: &Path, file: &str) -> Value {
    serde_json::from_slice(&fs::read(dir.join(file)).unwrap()).unwrap()
}

#[test]
fn offline_copy_is_relocatable_and_refuses_overwrite() {
    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("示例 空目录");
    assert!(unpack(&first));
    let file = first.join("observations.csv");
    let input = fs::read(&file).unwrap();
    fs::write(&file, "user data").unwrap();
    assert!(!unpack(&first));
    assert_eq!(fs::read_to_string(&file).unwrap(), "user data");
    fs::write(file, &input).unwrap();
    let dir = temp.path().join("移到新位置");
    fs::rename(&first, &dir).unwrap();
    let saved = json(&dir, "project.json");
    assert!(Path::new(saved["observations"].as_str().unwrap()).is_relative());
    let p = Project::load(&dir.join("project.json")).unwrap();
    assert_eq!(p.response, "presence");
    assert_eq!(p.models, ["GLM", "SRE"]);
    assert_eq!(p.layers.len(), 3);
    assert!(p.layers.iter().all(|p| p.starts_with(&dir) && p.is_file()));
    assert_eq!(p.observations, dir.join("observations.csv"));
    let count = csv::Reader::from_path(&p.observations)
        .unwrap()
        .records()
        .count();
    assert_eq!(count, 234);
    let out = temp.path().join("结果");
    let summary = execute(&p, &out).unwrap();
    assert_eq!((summary.presences, summary.background), (234, 1000));
    assert!(summary.metrics["AUCroc"].unwrap().is_finite());
    assert_eq!(summary.metrics, restore(&out).unwrap().unwrap().metrics);
    assert!(out.join("report.html").is_file());
    let replay = temp.path().join("重载投影");
    forecast(&out, &p.layers, &replay, &Progress::default()).unwrap();
    let current = "current/probability.tif";
    assert_eq!(
        fs::read(out.join(current)).unwrap(),
        fs::read(replay.join(current)).unwrap()
    );
    assert_eq!(fs::read(&p.observations).unwrap(), input);
    assert!(unpack(&first));
    assert_eq!(fs::read(first.join("observations.csv")).unwrap(), input);
}

#[test]
fn example_never_overwrites_an_existing_directory_or_file() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("keep");
    fs::create_dir(&target).unwrap();
    assert!(!unpack(&target));
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    let file = tmp.path().join("keep.json");
    fs::write(&file, b"untouched").unwrap();
    assert!(!unpack(&file));
    assert_eq!(fs::read(&file).unwrap(), b"untouched");
}

#[test]
fn worldclim_missing_sources_leave_no_project() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("sample");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
            .arg("--example-worldclim")
            .arg(dir.path())
            .arg(&destination)
            .output()
            .unwrap()
    };
    let missing = run();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("SDMFLOW_WORLDCLIM"));
    fs::write(dir.path().join("wc2.1_2.5m_bio_1.tif"), "wrong version").unwrap();
    let bad = run();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("SDMFLOW_WORLDCLIM"));
    assert!(!destination.exists());
}
