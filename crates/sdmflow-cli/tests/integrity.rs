use std::fs;
use std::process::Command;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sdmflow"))
}

#[test]
fn no_predictions_without_a_model() {
    let tmp = tempfile::tempdir().unwrap();
    let csv = tmp.path().join("points.csv");
    let out = tmp.path().join("export");
    fs::write(
        &csv,
        "species,longitude,latitude\nA,12,34\nA,17,23\nA,32,35\nA,14,23\nA,51,22\nA,33,48\n",
    )
    .unwrap();
    let r = cli()
        .arg("export")
        .arg(&csv)
        .args(["--no-maps", "--batch", "--output-dir"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(out.join("filtered_occurrences.csv").is_file());
    assert!(!out.join("ensemble_predictions.csv").exists());
    assert!(!out.join("ensemble_uncertainty.csv").exists());
}

#[test]
fn cannot_overwrite_source() {
    let tmp = tempfile::tempdir().unwrap();
    let csv = tmp.path().join("source.csv");
    let raw = "species,longitude,latitude,id\nA,12,34,a\n";
    fs::write(&csv, raw).unwrap();
    let r = cli()
        .arg("clean")
        .arg(&csv)
        .arg("--output")
        .arg(&csv)
        .output()
        .unwrap();
    assert!(!r.status.success());
    assert_eq!(fs::read_to_string(csv).unwrap(), raw);
}

#[test]
fn unimplemented_actions_are_not_successes() {
    for name in ["pause", "resume", "status", "diagnose"] {
        let r = cli().arg(name).output().unwrap();
        assert!(!r.status.success());
        assert!(String::from_utf8_lossy(&r.stderr).contains("SDMFLOW_UNAVAILABLE"));
    }
}

#[test]
fn manifest_cannot_overwrite_input() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("source.txt");
    fs::write(&path, "keep").unwrap();
    let res = cli()
        .arg("import")
        .arg(&path)
        .arg("--output")
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "keep");
    assert!(!res.status.success());
}
