use sdmflow_desktop::project::{evaluate_folds, execute, prepare, Progress, Project};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::Path};

fn fixture(root: &Path, method: &str, perturb: bool) -> Project {
    let file = root.join(format!("data-{perturb}.csv"));
    let mut csv = String::from("species,response,fold,site,lon,lat,a,b\n");
    for i in 0..60 {
        let site = i / 2;
        let lon = match site {
            0 => 179.9994,
            1 => -179.9994,
            _ => site as f64,
        } + (i % 2) as f64 * 0.00001;
        let a = if perturb && site == 1 {
            9000 + i
        } else {
            (i * 7) % 19
        };
        csv.push_str(&format!(
            "sp,{},{},S{site},{lon},0,{a},{}\n",
            i % 2,
            site % 3 + 1,
            (i * 13) % 23
        ));
    }
    fs::write(&file, csv).unwrap();
    let mut cfg = json!({"observations":file,"response":"binary","cv":method,"folds":3,
        "cv_buffer_km":0.25,"models":["GLM"],"weights":"uniform","seed":42,
        "table_columns":["a","b"],"importance_reps":1,
        "screen":{"max_correlation":0.95,"protect":["a"]}});
    if method == "group" {
        cfg["cv_group"] = json!("site");
    }
    if method == "grid" {
        cfg["cv_block_km"] = json!(0.05);
    }
    serde_json::from_value(cfg).unwrap()
}

fn read(dir: &Path, file: &str) -> Value {
    serde_json::from_slice(&fs::read(dir.join(file)).unwrap()).unwrap()
}

fn rows(dir: &Path, file: &str) -> Vec<csv::StringRecord> {
    csv::Reader::from_path(dir.join(file))
        .unwrap()
        .records()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn buffered_fold_keeps_original_oof_alignment_and_never_fits_excluded_rows() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = fixture(root, "user", false);
    p.tune = true;
    let prep = root.join("prepared");
    assert!(
        prepare(&p, &prep, &Progress::default())
            .unwrap()
            .validation_ready
    );
    let roles = rows(&prep, "cv_roles.csv");
    assert_eq!(roles.len(), 180);
    let counts = read(&prep, "cv_design.json");
    assert_eq!(
        counts["fold_counts"][0],
        json!({"fold":1,"training":38,"validation":20,"excluded":2})
    );
    assert_eq!(counts["fold_counts"][2]["training"], 40);
    assert_eq!(counts["full_fit_rows"], 60);
    let first = rows(&prep, "calibration.csv");
    assert_eq!(
        (&first[2][2], &first[2][3], &first[2][4], &first[2][5]),
        ("NA", "FALSE", "TRUE", "TRUE")
    );
    let predictor_rows = rows(&prep, "predictor_summary.csv");
    assert_eq!(predictor_rows.len(), 6);
    for r in predictor_rows.iter().filter(|r| &r[3] == "1") {
        assert_eq!(&r[4], "38");
    }
    let out = root.join("fit");
    execute(&p, &out).unwrap();
    assert_eq!(roles, rows(&out, "cv_roles.csv"));
    assert_eq!(read(&out, "variable_selection.json")["RUN1"]["n_train"], 38);
    let metrics = read(&out, "folds/RUN1/GLM/metrics.json");
    assert_eq!(metrics["n_train"], 38);
    assert_eq!(metrics["tuning"]["n_train"], 38);
    assert_eq!(metrics["n_test"], 20);
    let preds = rows(&out, "folds/RUN1/GLM/predictions.csv");
    assert_eq!(preds.len(), 58);
    assert!(!preds.iter().any(|r| matches!(&r[2], "4" | "5")));
    let scored = root.join("validate");
    evaluate_folds(&p, &scored, &Progress::default()).unwrap();
    assert_eq!(read(&scored, "cv_design.json")["full_fit_rows"], 0);
    let scores = rows(&scored, "samples.csv");
    assert_eq!(scores.len(), 60);
    for k in 1..=3 {
        let file = format!("folds/RUN{k}/GLM/predictions.csv");
        let archived = rows(&scored, &file);
        assert_eq!(archived, rows(&out, &file));
        for r in archived.iter().filter(|r| &r[0] == "validation") {
            let i = r[2].parse::<usize>().unwrap() - 2;
            assert_eq!(&scores[i][4], &r[4]);
        }
    }
    let mut other = fixture(root, "user", true);
    other.tune = true;
    let disturbed = root.join("changed");
    execute(&other, &disturbed).unwrap();
    for path in [
        "folds/RUN1/GLM/models.json",
        "folds/RUN1/GLM/metrics.json",
        "folds/RUN1/GLM/predictions.csv",
    ] {
        assert_eq!(
            fs::read(out.join(path)).unwrap(),
            fs::read(disturbed.join(path)).unwrap(),
            "{path}"
        );
    }
}

// All fixture latitudes are zero. Compute shortest equatorial arcs directly,
// independently of the production nearest-neighbor index.
fn verify_distances(roles: &[csv::StringRecord], fold: usize, radius: f64) {
    let selected = roles
        .iter()
        .filter(|r| r[2] == fold.to_string())
        .collect::<Vec<_>>();
    let lon = |r: &csv::StringRecord| r[6].parse::<f64>().unwrap();
    let held: Vec<_> = selected
        .iter()
        .filter(|r| &r[3] == "validation")
        .map(|r| lon(r))
        .collect();
    for row in selected.into_iter().filter(|r| &r[3] != "validation") {
        let near = held.iter().any(|&center| {
            let delta = (center - lon(row)).abs();
            delta.min(360. - delta).to_radians() * 6378.137 <= radius
        });
        assert_eq!(&row[3] == "excluded", near, "{row:?}");
    }
}

#[test]
fn each_grid_group_or_kfold_buffer_has_exactly_one_validation_role_per_row() {
    let d = tempfile::tempdir().unwrap();
    for method in ["grid", "group", "kfold"] {
        let mut p = fixture(d.path(), method, false);
        p.tune = method == "group";
        let out = d.path().join(method);
        execute(&p, &out).unwrap();
        let roles = rows(&out, "cv_roles.csv");
        assert_eq!(roles.iter().filter(|r| &r[3] == "validation").count(), 60);
        for k in 1..=3 {
            verify_distances(&roles, k, p.cv_buffer_km);
            let selected = |role: &str| -> BTreeSet<String> {
                roles
                    .iter()
                    .filter(|r| r[2] == k.to_string() && &r[3] == role)
                    .map(|r| r[1].to_owned())
                    .collect()
            };
            let train = selected("training");
            let validation = selected("validation");
            let omitted = selected("excluded");
            assert_eq!(train.len() + validation.len() + omitted.len(), 60);
            let folder = format!("folds/RUN{k}/GLM/predictions.csv");
            let preds = rows(&out, &folder);
            assert_eq!(preds.len(), train.len() + validation.len());
            assert!(preds.iter().all(|r| !omitted.contains(&r[2])));
            if p.tune {
                let inner = rows(&out, &format!("inner_GLM_RUN{k}.csv"));
                assert_eq!(
                    inner
                        .iter()
                        .map(|r| r[1].to_owned())
                        .collect::<BTreeSet<_>>(),
                    train
                );
            }
        }
    }
}

#[test]
fn buffers_can_be_reviewed_when_training_is_empty_but_cannot_be_fitted() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = fixture(dir.path(), "user", false);
    p.cv_buffer_km = 20040.;
    let out = dir.path().join("prepare");
    assert!(
        !prepare(&p, &out, &Progress::default())
            .unwrap()
            .validation_ready
    );
    assert_eq!(
        read(&out, "cv_design.json")["fold_counts"][0]["training"],
        0
    );
    let err = execute(&p, &dir.path().join("invalid")).err().unwrap();
    assert!(err.to_string().contains("SDMFLOW_CV_BUFFER_EMPTY"));
}

#[test]
fn fold_ensembles_and_group_diagnostics_use_only_actual_common_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = fixture(root, "user", true);
    p.member_source = "folds".into();
    p.em_by = "PA+run".into();
    p.models = vec!["GLM".into(), "SRE".into()];
    p.group_diagnostics = Some(
        serde_json::from_value(json!({
            "groups":["PA1_RUN1"],"variables":["a"],"importance_reps":1,"curve_points":5
        }))
        .unwrap(),
    );
    let out = root.join("members");
    execute(&p, &out).unwrap();
    let folder = out.join("ensembles/PA1_RUN1");
    let group = rows(&folder, "group_predictions.csv");
    assert_eq!(group.len(), 58);
    assert_eq!(group.iter().filter(|r| &r[0] == "calibration").count(), 38);
    assert!(!group.iter().any(|r| matches!(&r[1], "4" | "5")));
    let used = rows(&folder, "group_training.csv");
    assert_eq!(used.len(), 38);
    assert!(used.iter().all(|r| !matches!(&r[1], "4" | "5")));
    assert_eq!(read(&folder, "group_diagnostics.json")["n"], 38);
}

#[test]
fn repeated_kfold_preserves_na_masks_and_validates_the_original_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = fixture(root, "kfold", false);
    p.cv_repetitions = 2;
    let pre = root.join("pre");
    assert!(
        prepare(&p, &pre, &Progress::default())
            .unwrap()
            .validation_ready
    );
    let out = root.join("repeated");
    execute(&p, &out).unwrap();
    let merged = rows(&out, "calibration.csv");
    assert_eq!(merged, rows(&pre, "calibration.csv"));
    let mut n = 0;
    for (j, job) in ["PA1_RUN1", "PA1_RUN2"].iter().enumerate() {
        let masks = rows(&out.join(job), "calibration.csv");
        for (r, all) in masks.iter().zip(&merged) {
            assert_eq!(&r[0], &all[0]);
            for k in 2..6 {
                assert_eq!(&r[k], &all[k + j * 4]);
                n += usize::from(&r[k] == "NA");
            }
            assert_eq!(&r[5], "TRUE");
        }
    }
    assert!(n > 0);
}

#[test]
fn unsupported_aoa_with_multifold_buffer_is_blocked_before_training() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = fixture(tmp.path(), "user", false);
    p.aoa = true;
    assert!(execute(&p, &tmp.path().join("bad-aoa"))
        .err()
        .unwrap()
        .to_string()
        .contains("SDMFLOW_CV_BUFFER_AOA"));
}
