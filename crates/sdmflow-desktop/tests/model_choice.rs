use sdmflow_desktop::project::{self, Progress, Project};
use sdmflow_engine::{
    model_choice::{fold_statistics, information_criterion},
    models::Fitted,
};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} versus {b}");
}

fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn aicc_uses_normalized_raw_intensity_and_occurrence_count_not_background_size() {
    // Four presences have raw intensities 2,2,1,1; two quadrature points sum to 4.
    let log2 = 2f64.ln();
    for offset in [0., 800., -900.] {
        let rows = [log2 + offset, log2 + offset, offset, offset];
        let background = [offset, 3f64.ln() + offset];
        let ic = information_criterion(&rows, &background, 1).unwrap();
        close(ic.log_likelihood, -64f64.ln());
        close(ic.aicc, 2. * 64f64.ln() + 4.);
    }
    assert!(information_criterion(&[0., 0.], &[0., 1.], 1).is_err());
    assert!(information_criterion(&[0., 0., 0.], &[], 1).is_err());
    assert!(information_criterion(&[0., f64::NAN, 0.], &[1.], 1).is_err());
}

#[test]
fn omission_uses_training_presence_cutoffs_with_ties_retained() {
    let train = (0..=10).map(|i| (i + 2) as f64 / 20.).collect::<Vec<_>>();
    let stats = fold_statistics(
        &train,
        &[1., 1., 1., 1., 0., 0.],
        &[0.05, 0.1, 0.15, 0.4, 0.1, 0.3],
    )
    .unwrap();
    close(stats.mtp_threshold, 0.10);
    close(stats.p10_threshold, 0.15);
    close(stats.or_mtp, 0.25);
    close(stats.or10, 0.5);
    close(stats.auc, 3.5 / 8.);
    assert_eq!(stats.validation_presences, 4);
    assert!(fold_statistics(&train, &[1., 1.], &[0.2, 0.4]).is_err());
}

fn fixture(root: &Path, flip_fold: bool, flip_test: bool) -> Value {
    let file = root.join("records.csv");
    let mut rows = String::from("species,response,pa1,fold,a,b\n");
    for i in 0..120 {
        let k = i % 3 + 1;
        let y = usize::from((i % 5 >= 3) ^ (flip_fold && k == 1));
        rows.push_str(&format!("sp,{y},1,{k},{},{}\n", i % 5, i));
    }
    fs::write(&file, rows).unwrap();
    let eval = root.join("external.csv");
    let mut rows = String::from("species,response,a,b\n");
    for i in 0..12 {
        rows.push_str(&format!(
            "sp,{},{},{}\n",
            (i % 2) ^ usize::from(flip_test),
            i % 5,
            200 + i
        ));
    }
    fs::write(&eval, rows).unwrap();
    json!({
        "observations":file,"evaluation":eval,"models":["MAXNET"],"table_columns":["a","b"],
        "weights":"uniform","response":"presence","pseudo_absence":"user","cv":"user",
        "importance_reps":0,"tune":true,
        "parameters":{"maxnet_iterations":1800,"maxnet_restart":true},
        "search":{"MAXNET":{"axes":{"maxnet_features":["L","LQ"],"maxnet_penalty":[1.0,2.0]},
            "budget":4,"folds":2,
            "selection":{"order":["or10","auc","ncoef","aicc"],"aicc_domain":"training_background",
                "retain_candidates":true}}}
    })
}

fn run(dir: &Path, cfg: Value) -> Value {
    let p: Project = serde_json::from_value(cfg).unwrap();
    project::execute(&p, dir).unwrap();
    read(dir.join("metrics.json"))["MAXNET"]["tuning"].clone()
}

#[test]
fn outer_and_external_label_changes_leave_candidate_audit_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let original = run(&root.join("original"), fixture(root, false, false));
    let external = run(&root.join("external"), fixture(root, false, true));
    assert_eq!(original, external);
    let changes = run(&root.join("changed"), fixture(root, true, false));
    assert_eq!(original[0], changes[0]);
    let run = &original[0];
    assert_eq!(run["holdout"], 1);
    assert_eq!(run["n_train"], 80);
    assert_eq!(run["selection"]["aicc_domain"], "training_background");
    assert_eq!(run["candidates"].as_array().unwrap().len(), 4);
    for candidate in run["candidates"].as_array().unwrap() {
        assert_eq!(candidate["presence_n"], 32);
        assert_eq!(candidate["background_n"], 48);
        assert_eq!(candidate["inner"].as_array().unwrap().len(), 2);
        assert!(candidate["auc"].is_number());
    }
}

#[test]
fn winner_is_the_lowest_aicc_and_csv_reconstructs_scores_and_membership() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = fixture(root, false, false);
    cfg["search"]["MAXNET"]["selection"]["order"] = json!(["aicc", "ncoef"]);
    let out = root.join("audit");
    let all = run(&out, cfg);
    let result = &all[0];
    let selection = &result["selection"];
    let folder = out.join(selection["folder"].as_str().unwrap());
    let scores = csv::Reader::from_path(folder.join("candidates.csv"))
        .unwrap()
        .records()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(scores.len(), 4);
    let trials = result["candidates"].as_array().unwrap();
    let chosen: Vec<_> = trials.iter().filter(|c| c["selected"] == true).collect();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0]["value"], result["chosen"]);
    close(chosen[0]["delta_aicc"].as_f64().unwrap(), 0.);
    let weight: f64 = trials.iter().filter_map(|c| c["aic_weight"].as_f64()).sum();
    close(weight, 1.);
    let accepted: Vec<_> = trials.iter().filter(|c| c["aicc"].is_number()).collect();
    assert!(accepted.len() >= 2);
    let mut file = csv::Reader::from_path(folder.join("predictions.csv")).unwrap();
    let hdr = file.headers().unwrap().clone();
    let column = |name: &str| hdr.iter().position(|t| t == name).unwrap();
    let rows = file.records().collect::<Result<Vec<_>, _>>().unwrap();
    for trial in accepted {
        let id = trial["id"].as_u64().unwrap();
        let mut present = Vec::new();
        let mut bg = Vec::new();
        let mut held = std::collections::BTreeSet::new();
        let audit = read(folder.join(format!("trial_{id:03}_refit.json")));
        assert_eq!(audit["formal_member"], false);
        let fitted: Fitted = serde_json::from_value(audit["model"].clone()).unwrap();
        for record in rows
            .iter()
            .filter(|r| r[column("candidate")].parse::<u64>().unwrap() == id)
        {
            let row = record[column("source_row")].parse::<usize>().unwrap() - 2;
            assert!(row < 120 && row % 3 != 0);
            let role = &record[column("partition")];
            if role == "validation" {
                assert!(held.insert(row));
            }
            if role != "refit" {
                continue;
            }
            let log_raw = record[column("log_raw")].parse::<f64>().unwrap();
            close(
                log_raw,
                fitted
                    .maxnet_log_raw(&[(row % 5) as f64, row as f64])
                    .unwrap(),
            );
            if row % 5 >= 3 {
                present.push(log_raw.exp());
            } else {
                bg.push(log_raw.exp());
            }
        }
        assert_eq!(held.len(), 80);
        assert_eq!((present.len(), bg.len()), (32, 48));
        let k = fitted.maxnet_ncoef().unwrap() as f64;
        let denom = bg.iter().sum::<f64>();
        let ll = present.iter().map(|v| (v / denom).ln()).sum::<f64>();
        close(trial["log_likelihood"].as_f64().unwrap(), ll);
        close(
            trial["aicc"].as_f64().unwrap(),
            -2. * ll + 2. * k + 2. * k * (k + 1.) / (32. - k - 1.),
        );
        assert_eq!(trial["ncoef"], k as u64);
    }
    assert_eq!(project::projection_catalog(&out).unwrap().len(), 5);
}

#[test]
fn validation_only_excludes_full_refit_and_retention_is_explicit() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = fixture(tmp.path(), false, false);
    cfg["search"]["MAXNET"]["selection"] = json!({"order":["auc","ncoef"]});
    let out = tmp.path().join("validation");
    let p: Project = serde_json::from_value(cfg).unwrap();
    project::evaluate_folds(&p, &out, &Progress::default()).unwrap();
    let report = read(out.join("metrics.json"));
    assert!(!out.join("models.json").exists());
    assert!(!out.join("folds/selection/MAXNET/RUN0").exists());
    for r in report["MAXNET"]["tuning"].as_array().unwrap() {
        assert_ne!(r["holdout"], 0);
        let dir = out.join(r["selection"]["folder"].as_str().unwrap());
        assert!(dir.join("predictions.csv").is_file());
        assert!(!dir.join("trial_001_refit.json").exists());
        for trial in r["candidates"].as_array().unwrap() {
            assert!(trial["aicc"].is_null());
            assert_eq!(trial["aicc_status"], "not_requested");
        }
    }
}

#[test]
fn missing_normalization_and_incompatible_designs_fail_before_fit() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("invalid");
    for reason in [
        "missing",
        "weighted",
        "binary",
        "duplicate",
        "disabled",
        "scale",
    ] {
        let mut cfg = fixture(tmp.path(), false, false);
        match reason {
            "missing" => cfg["search"]["MAXNET"]["selection"]["aicc_domain"] = Value::Null,
            "weighted" => cfg["weights"] = json!("user"),
            "binary" => {
                cfg["response"] = json!("binary");
                cfg["pseudo_absence"] = json!("random");
            }
            "duplicate" => cfg["search"]["MAXNET"]["selection"]["order"] = json!(["auc", "auc"]),
            "disabled" => cfg["tune"] = json!(false),
            _ => cfg["scale_models"] = json!(true),
        }
        let raw: Project = serde_json::from_value(cfg).unwrap();
        let error = project::execute(&raw, &out).unwrap_err().to_string();
        assert!(error.contains("SDMFLOW_CHOICE"), "{reason}: {error}");
        assert!(!out.exists());
    }
}

#[test]
fn ranking_is_explicit_and_disqualification_is_separate_from_order() {
    use sdmflow_engine::model_choice::{Policy, Summary};
    let simple = Summary {
        auc: 0.78,
        or10: 0.07,
        or_mtp: 0.01,
        ncoef: 2,
        aicc: Some(510.),
        converged: true,
    };
    let complex = Summary {
        auc: 0.83,
        or10: 0.16,
        or_mtp: 0.05,
        ncoef: 8,
        aicc: Some(512.),
        converged: false,
    };
    let policy: Policy = serde_json::from_value(json!({"order":["or10","auc","ncoef"]})).unwrap();
    assert!(policy.compare(&simple, &complex).is_lt());
    let by_auc: Policy =
        serde_json::from_value(json!({"order":["auc","or_mtp"],"max_or10":0.1})).unwrap();
    assert!(by_auc.compare(&simple, &complex).is_gt());
    assert_eq!(by_auc.exclusion(&complex), Some("or10_above_limit"));
    assert_eq!(by_auc.exclusion(&simple), None);
    let by_fit: Policy =
        serde_json::from_value(json!({"order":["ncoef"],"require_convergence":true})).unwrap();
    assert_eq!(by_fit.exclusion(&complex), Some("not_converged"));
}

#[test]
fn screened_out_variable_is_removed_before_native_likelihood_and_failed_candidates_are_visible() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = fixture(tmp.path(), false, false);
    let path = tmp.path().join("records.csv");
    let mut csv = String::from("species,response,pa1,fold,a,b\n");
    for i in 0..120 {
        let a = i % 5;
        csv.push_str(&format!(
            "sp,{},1,{},{a},{}\n",
            usize::from(a >= 3),
            i % 3 + 1,
            2 * a
        ));
    }
    fs::write(&path, csv).unwrap();
    cfg["evaluation"] = Value::Null;
    cfg["screen"] = json!({"max_correlation":0.99,"protect":["a"]});
    cfg["search"]["MAXNET"]["axes"]["maxnet_features"] = json!(["L", "LP"]);
    cfg["search"]["MAXNET"]["selection"]["order"] = json!(["auc", "or10"]);
    let out = tmp.path().join("screened");
    let results = run(&out, cfg);
    let first = &results[0];
    assert_eq!(first["search"]["failed"], 2);
    assert_eq!(first["chosen"]["maxnet_features"], "L");
    let mut good = 0;
    for trial in first["candidates"].as_array().unwrap() {
        if trial["value"]["maxnet_features"] == "LP" {
            assert_eq!(trial["eligible"], false);
            assert!(trial["error"]
                .as_str()
                .unwrap()
                .contains("SDMFLOW_MAXNET_PRODUCT"));
        } else {
            good += 1;
            assert_eq!(trial["refit"]["selected_indices"], json!([0]));
            let id = trial["id"].as_u64().unwrap();
            let f = out
                .join(first["selection"]["folder"].as_str().unwrap())
                .join(format!("trial_{id:03}_refit.json"));
            let replay: Fitted = serde_json::from_value(read(f)["model"].clone()).unwrap();
            close(
                replay.maxnet_log_raw(&[2., 4.]).unwrap(),
                replay.maxnet_log_raw(&[2., 9999.]).unwrap(),
            );
        }
    }
    assert_eq!(good, 2);
}

#[test]
fn manual_fold_reconstruction_from_csv_matches_omissions_auc_and_each_validation_row() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = fixture(tmp.path(), false, false);
    let out = tmp.path().join("folds");
    let records = run(&out, cfg);
    let trial = &records[0]["candidates"][0];
    let id = trial["id"].as_u64().unwrap();
    let dir = out.join(records[0]["selection"]["folder"].as_str().unwrap());
    let mut file = csv::Reader::from_path(dir.join("predictions.csv")).unwrap();
    let header = file.headers().unwrap().clone();
    let col = |name: &str| header.iter().position(|h| h == name).unwrap();
    let records = file.records().collect::<Result<Vec<_>, _>>().unwrap();
    let mut observed = std::collections::BTreeSet::new();
    for inner in trial["inner"].as_array().unwrap() {
        let fold = inner["fold"].as_u64().unwrap();
        let mut train = Vec::new();
        let mut positives = Vec::new();
        let mut negatives = Vec::new();
        let audit = read(dir.join(format!("trial_{id:03}_inner_{fold}.json")));
        let fit: Fitted = serde_json::from_value(audit["model"].clone()).unwrap();
        for r in &records {
            if r[col("candidate")].parse::<u64>().unwrap() != id
                || r[col("inner_fold")].parse::<u64>().unwrap() != fold
            {
                continue;
            }
            let source = r[col("source_row")].parse::<usize>().unwrap() - 2;
            let score = r[col("score")].parse::<f64>().unwrap();
            close(score, fit.predict(&[(source % 5) as f64, source as f64]));
            let presence = source % 5 >= 3;
            if &r[col("partition")] == "training" {
                if presence {
                    train.push(score);
                }
            } else {
                assert_eq!(&r[col("partition")], "validation");
                assert!(observed.insert(source));
                if presence {
                    positives.push(score)
                } else {
                    negatives.push(score)
                }
            }
        }
        train.sort_unstable_by(f64::total_cmp);
        assert_eq!(train.len(), 16);
        let lowest = train[0];
        let tenth = (train[1] + train[2]) / 2.;
        let omission = |cut: f64| {
            positives.iter().filter(|&&v| v < cut).count() as f64 / positives.len() as f64
        };
        close(omission(lowest), inner["or_mtp"].as_f64().unwrap());
        close(omission(tenth), inner["or10"].as_f64().unwrap());
        let mut wins = 0.;
        for a in &positives {
            for b in &negatives {
                if a > b {
                    wins += 1.
                } else if a == b {
                    wins += 0.5;
                }
            }
        }
        close(
            wins / (positives.len() * negatives.len()) as f64,
            inner["auc"].as_f64().unwrap(),
        );
    }
    assert_eq!(observed.len(), 80);
}

#[test]
fn omission_requires_no_claim_that_observed_absences_are_background_samples() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fixture(dir.path(), false, false);
    cfg["response"] = json!("binary");
    cfg["pseudo_absence"] = json!("random");
    cfg["search"]["MAXNET"]["selection"] = json!({"order":["or_mtp","auc"]});
    let records = run(&dir.path().join("result"), cfg);
    let sample = &records[0];
    assert_eq!(sample["selection"]["negative_role"], "observed_absence");
    for candidate in sample["candidates"].as_array().unwrap() {
        assert!(candidate["background_n"].is_null());
        assert_eq!(candidate["negative_n"], 48);
        assert_eq!(candidate["aicc_status"], "not_requested");
        assert!(candidate["aicc"].is_null());
    }
}

#[test]
fn impossible_convergence_constraints_leave_no_formal_result() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fixture(dir.path(), false, false);
    cfg["parameters"] = json!({"maxnet_iterations":50});
    cfg["search"]["MAXNET"]["axes"] = json!({"maxnet_penalty":[0.001],"maxnet_features":["LQH"]});
    cfg["search"]["MAXNET"]["selection"] = json!({"order":["auc"],"require_convergence":true});
    let dest = dir.path().join("no_winner");
    let p: Project = serde_json::from_value(cfg).unwrap();
    let message = project::execute(&p, &dest).unwrap_err().to_string();
    assert!(
        message.contains("SDMFLOW_CHOICE_EMPTY") && message.contains("not_converged"),
        "{message}"
    );
    assert!(!dest.exists());
}
