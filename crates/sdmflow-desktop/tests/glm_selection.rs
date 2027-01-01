//! GLM formula selection must be an inner training operation, never a whole-data prefilter.
use sdmflow_desktop::project::{run_with, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};
fn config(d: &Path) -> Project {
    let file = d.join("data.csv");
    let mut csv = "species,presence,a,b,training\n".to_string();
    for i in 0..180 {
        let a = (i * 31 % 193) as f64 / 50. - 2.;
        let b = (i * 73 % 199) as f64 / 50. - 2.;
        let y = u8::from((a + b * b) > 1. || i % 9 == 0) ^ u8::from(i % 17 == 0);
        csv.push_str(&format!("demo,{y},{a},{b},{}\n", i % 4 != 0));
    }
    fs::write(&file, csv).unwrap();
    serde_json::from_value(json!({"observations":file,"response":"binary","cv":"calibration",
        "calibration_column":"training","models":["GLM"],"table_columns":["a","b"],"weights":"uniform",
        "parameters":{"glm_tuning":{"do_formula":true,"do_step_aic":true,"metric_aic":"BIC_n","metric_eval":"TSS"}}})).unwrap()
}
#[test]
fn glm_selection_is_per_fit_replayable_and_excludes_the_validation_partition() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let p = config(root);
    let run = |name: &str| {
        let out = root.join(name);
        run_with(&p, &out, &Progress::default()).unwrap();
        let info: Value =
            serde_json::from_slice(&fs::read(out.join("metrics.json")).unwrap()).unwrap();
        assert_eq!(info["GLM"]["glm_selection"]["n_train"], 180);
        assert_eq!(info["GLM"]["folds"][0]["glm_selection"]["n_train"], 135);
        assert_eq!(info["GLM"]["effective_settings"]["ridge"], 0.);
        let restored = sdmflow_desktop::project::restore(&out).unwrap().unwrap();
        assert_eq!(restored.presences + restored.background, 180);
        info["GLM"]["folds"][0]["glm_selection"].clone()
    };
    let before = run("before");
    let mut rows = csv::Reader::from_path(&p.observations).unwrap();
    let mut changed = Vec::new();
    for row in rows.records() {
        let row = row.unwrap();
        let mut fields = row.iter().map(str::to_string).collect::<Vec<_>>();
        if fields[4] == "false" {
            fields[1] = if fields[1] == "0" { "1" } else { "0" }.into();
        }
        changed.push(fields.join(","));
    }
    fs::write(
        &p.observations,
        format!("species,presence,a,b,training\n{}", changed.join("\n")),
    )
    .unwrap();
    assert_eq!(run("new_labels"), before);
}
#[test]
fn glm_formula_search_has_explicit_compatibility_checks() {
    let d = tempfile::tempdir().unwrap();
    let p = config(d.path());
    for (i, settings) in [
        json!({"models":["SRE"]}),
        json!({"tune":true}),
        json!({"response":"relative"}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut config = serde_json::to_value(&p).unwrap();
        for (k, v) in settings.as_object().unwrap() {
            config[k] = v.clone()
        }
        let invalid: Project = serde_json::from_value(config).unwrap();
        let err = run_with(
            &invalid,
            &d.path().join(format!("case-{i}")),
            &Progress::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("SDMFLOW_GLM_"), "{err}");
    }
}
