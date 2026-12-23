use sdmflow_desktop::project::{execute, forecast, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn job(dir: &Path) -> Project {
    let file = dir.join("obs.csv");
    let mut data = "species,response,fold,var_a,var_b\n".to_string();
    for i in 0..90 {
        let y = usize::from((i * 7) % 19 < 9);
        data.push_str(&format!(
            "A,{},{},{},{}\n",
            y,
            1 + i % 3,
            (i * 7) % 19,
            i % 13
        ));
    }
    fs::write(&file, data).unwrap();
    serde_json::from_value(json!({
        "observations": file,"response":"binary","cv":"user","table_columns":["var_a","var_b"],
        "models":["GLM","SRE"],"member_source":"folds","em_by":"all",
        "selection_metric":"AUCroc","selection_dataset":"validation","weights":"uniform","importance_reps":0
    })).unwrap()
}
fn read(file: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}
fn csv(file: &Path) -> Vec<csv::StringRecord> {
    csv::Reader::from_path(file)
        .unwrap()
        .records()
        .map(|r| r.unwrap())
        .collect()
}
#[test]
fn calibration_fits_are_preserved_and_replay_exactly() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = job(root);
    let first = root.join("first");
    execute(&p, &first).unwrap();
    let catalog = read(first.join("catalog.json"));
    assert_eq!(catalog["members"].as_array().unwrap().len(), 8);
    let values = csv(&first.join("samples.csv"));
    let mut means = vec![0.; 90];
    for fold in 1..=3 {
        for (i, algo) in ["GLM", "SRE"].iter().enumerate() {
            let dir = first.join(format!("folds/RUN{fold}/{algo}"));
            let details = read(dir.join("metrics.json"));
            assert_eq!(details["fold"], fold);
            assert_eq!(details["n_train"], 60);
            assert_eq!(details["n_test"], 30);
            let out = root.join(format!("rerun{fold}{algo}"));
            forecast(&dir, &[p.observations.clone()], &out, &Progress::default()).unwrap();
            let lines = csv(&out.join("current/predictions.csv"));
            assert_eq!(lines.len(), 90);
            for (j, row) in lines.iter().enumerate() {
                let score: f64 = row[1].parse().unwrap();
                means[j] += score / 6.;
                if j % 3 + 1 == fold {
                    assert!((score - values[j][8 + i].parse::<f64>().unwrap()).abs() < 1e-10);
                }
            }
        }
    }
    let group = first.join("ensembles/all");
    let members = read(group.join("members.json"));
    assert_eq!(members["members"].as_array().unwrap().len(), 6);
    let file = group.join("current/predictions.csv");
    for (j, row) in csv(&file).iter().enumerate() {
        assert!((row[7].parse::<f64>().unwrap() - means[j]).abs() < 1e-10)
    }
    let out = root.join("forecast");
    forecast(
        &group,
        &[p.observations.clone()],
        &out,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(
        fs::read(&file).unwrap(),
        fs::read(out.join("current/predictions.csv")).unwrap()
    );
    let restored = root.join("restored");
    execute(&p, &restored).unwrap();
    assert_eq!(read(restored.join("audit.json"))["reused_folds"], 6);
    assert_eq!(
        fs::read(first.join("catalog.json")).unwrap(),
        fs::read(restored.join("catalog.json")).unwrap()
    );
}
#[test]
fn grouping_honors_folds_subset_and_reference_weighting() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = job(root);
    p.em_by = "PA+run".into();
    let out = root.join("by_fold");
    execute(&p, &out).unwrap();
    for i in 1..=3 {
        let members = read(out.join(format!("ensembles/PA1_RUN{i}/members.json")));
        assert_eq!(members["members"].as_array().unwrap().len(), 2);
        assert_eq!(members["weights"], json!([1.0, 0.0]));
    }
    p.em_by = "algo".into();
    let out = root.join("by_algo");
    execute(&p, &out).unwrap();
    assert_eq!(
        read(out.join("ensembles/GLM/members.json"))["members"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        read(out.join("ensembles/SRE/members.json"))["weighted_available"],
        false
    );
    let mut cfg = serde_json::to_value(&p).unwrap();
    cfg["chosen_members"] = json!(["PA1_RUN2_GLM", "PA1_RUN3_SRE"]);
    cfg["em_by"] = json!("all");
    let chosen: Project = serde_json::from_value(cfg.clone()).unwrap();
    let dest = root.join("chosen");
    execute(&chosen, &dest).unwrap();
    let members = read(dest.join("ensembles/all/members.json"));
    assert_eq!(members["members"], cfg["chosen_members"]);
    cfg["chosen_members"] = json!(["PA1_RUN19_GLM"]);
    let unknown: Project = serde_json::from_value(cfg).unwrap();
    let bad = root.join("missing");
    assert!(execute(&unknown, &bad).is_err());
    assert!(!bad.exists());
}
#[test]
fn tuned_checkpoint_recovers_without_accepting_damage() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = job(root);
    p.tune = true;
    let a = root.join("run");
    execute(&p, &a).unwrap();
    let cache = fs::read_dir(root.join(".sdmflow-cache"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let damaged = cache.join("GLM-2.fold");
    assert!(damaged.is_file());
    fs::write(&damaged, "truncated").unwrap();
    let b = root.join("redo");
    execute(&p, &b).unwrap();
    assert_eq!(read(b.join("audit.json"))["reused_folds"], 5);
    assert_eq!(read(a.join("metrics.json")), read(b.join("metrics.json")));
    assert_eq!(
        fs::read(a.join("samples.csv")).unwrap(),
        fs::read(b.join("samples.csv")).unwrap()
    );
}

#[test]
fn biomod_calibration_matrix_can_hold_out_the_same_row_twice() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = job(root);
    let mut data =
        String::from("species,response,var_a,var_b,_allData_RUN1,_allData_RUN2,_allData_allRun\n");
    for i in 0..64 {
        data.push_str(&format!(
            "sp,{},{},{},{},{},TRUE\n",
            i % 2,
            i,
            (i * 7) % 17,
            i % 8 >= 4,
            i % 8 < 2 || i % 8 >= 6
        ));
    }
    fs::write(&p.observations, data).unwrap();
    p.cv = "calibration".into();
    let out = root.join("mask");
    execute(&p, &out).unwrap();
    assert_eq!(read(out.join("runs.json")).as_array().unwrap().len(), 2);
    for rep in 1..=2 {
        let d = out.join(format!("PA1_RUN{rep}"));
        let all = csv(&d.join("samples.csv"));
        assert_eq!(all.len(), 64);
        for (i, r) in all.iter().enumerate() {
            let held = if rep == 1 {
                i % 8 < 4
            } else {
                (2..6).contains(&(i % 8))
            };
            assert_eq!(r[5].parse::<usize>().unwrap(), usize::from(held));
            assert_eq!(r[8].is_empty(), !held);
        }
    }
    let members = read(out.join("ensembles/all/members.json"));
    assert_eq!(members["members"].as_array().unwrap().len(), 4);
}

#[test]
fn background_candidates_are_read_without_imputing_absences() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = job(root);
    let mut raw = "species,response,var_a,var_b\n".to_owned();
    for i in 0..60 {
        raw.push_str(&format!(
            "sp,{},{},{}\n",
            if i < 16 {
                "1"
            } else if i % 2 == 0 {
                "NA"
            } else {
                ""
            },
            i,
            (i * 7) % 13
        ));
    }
    fs::write(&p.observations, &raw).unwrap();
    p.response = "presence".into();
    p.cv = "kfold".into();
    p.folds = 4;
    p.background = 18;
    let out = root.join("presence");
    let report = execute(&p, &out).unwrap();
    assert_eq!((report.presences, report.background), (16, 18));
    for r in csv(&out.join("samples.csv")) {
        let source = r[1].parse::<usize>().unwrap() - 2;
        assert_eq!(r[6].parse::<usize>().unwrap(), source);
        assert_eq!(&r[4], if source < 16 { "1" } else { "0" });
    }
    fs::write(&p.observations, raw.replace("NA", "0")).unwrap();
    assert!(execute(&p, &root.join("false_negatives")).is_err());
}
#[test]
fn external_species_and_response_as_predictor_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = job(root);
    let external = root.join("external.csv");
    fs::write(
        &external,
        "species,response,var_a,var_b\nother,0,18,22\nother,1,16,21\n",
    )
    .unwrap();
    p.evaluation = Some(external);
    assert!(execute(&p, &root.join("wrong_species"))
        .unwrap_err()
        .to_string()
        .contains("SPECIES"));
    p.evaluation = None;
    p.table_columns.push("response".into());
    assert!(execute(&p, &root.join("leak"))
        .unwrap_err()
        .to_string()
        .contains("PREDICTOR"));
}

#[test]
fn existing_catalog_can_be_recombined_without_training_and_requires_validated_artifacts() {
    use sdmflow_desktop::project::reassemble;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = job(root);
    let base = root.join("base");
    execute(&p, &base).unwrap();
    let projection = root.join("project.csv");
    fs::write(&projection, "var_a,var_b\n2,3\n7,8\n").unwrap();
    fs::rename(&p.observations, root.join("archived.csv")).unwrap();
    p.chosen_members = vec!["PA1_RUN3_GLM".into(), "PA1_RUN1_SRE".into()];
    p.ensemble = "EMwmean".into();
    p.member_source = "folds".into();
    let dest = root.join("selected");
    reassemble(
        &base,
        &p,
        &[projection.clone()],
        &dest,
        &Progress::default(),
    )
    .unwrap();
    let group = dest.join("ensembles/all");
    let members = read(group.join("members.json"));
    assert_eq!(members["weights"], json!([0., 1.]));
    let predictions = csv(&group.join("current/predictions.csv"));
    for row in predictions {
        assert_eq!(
            row[2].parse::<f64>().unwrap(),
            row[3].parse::<f64>().unwrap()
        );
    }
    let bad = root.join("invalid");
    let mut catalog = read(base.join("catalog.json"));
    catalog["members"][0]["hash"] = json!("untrusted");
    fs::write(base.join("catalog.json"), catalog.to_string()).unwrap();
    let err = reassemble(&base, &p, &[projection], &bad, &Progress::default())
        .unwrap_err()
        .to_string();
    assert!(err.contains("CHECKSUM"), "{err}");
    assert!(!bad.exists());
}
#[test]
fn a_missing_metric_is_not_a_passing_score() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut p = job(root);
    p.selection_dataset = "evaluation".into();
    assert!(execute(&p, &root.join("absent")).is_err());
    p.selection_dataset = "validation".into();
    p.score_threshold = Some(1.1);
    assert!(execute(&p, &root.join("filtered")).is_err());
    p.score_threshold = None;
    p.member_source = "full".into();
    assert!(execute(&p, &root.join("no_folds")).is_err());
    p.member_source = "folds".into();
    p.selection_metric = Some("user".into());
    p.user_scores.insert("PA1_RUN2_GLM".into(), 0.8);
    let out = root.join("manual");
    execute(&p, &out).unwrap();
    assert_eq!(
        read(out.join("ensembles/all/members.json"))["members"],
        json!(["PA1_RUN2_GLM"])
    );
}

#[test]
fn analysis_and_odmap_reflect_measurements_and_preserve_missing_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = job(root);
    p.bivariate = true;
    p.importance_reps = 2;
    let mut opts = serde_json::to_value(&p).unwrap();
    opts["odmap"] = json!({"1":"My Study","2":"Team","7":"wrong value"});
    let cfg: Project = serde_json::from_value(opts.clone()).unwrap();
    assert!(execute(&cfg, &root.join("wrong")).is_err());
    opts["odmap"] = json!({"1":"My Study","2":"Team","5":"Assess habitat suitability"});
    let cfg: Project = serde_json::from_value(opts).unwrap();
    let out = root.join("final");
    execute(&cfg, &out).unwrap();
    let r = csv(&out.join("ODMAP.csv"));
    assert_eq!(r.len(), 84);
    assert_eq!(&r[0][3], "My Study");
    assert_eq!(&r[1][3], "Team");
    assert!(r[2][3].is_empty());
    assert_eq!(&r[6][3], "A");
    assert_eq!(&r[30][3], "90");
    let h = fs::read_to_string(out.join("report.html")).unwrap();
    for item in [
        "Q-Q",
        "残差分布",
        "样本序号",
        "拟合值",
        "R²",
        "ODMAP",
        "My Study",
    ] {
        assert!(h.contains(item), "{item}");
    }
    assert_eq!(csv(&out.join("curves.csv")).len(), 2 * 2 * 100);
    assert_eq!(csv(&out.join("bivariate.csv")).len(), 2 * 25 * 25);
    assert_eq!(csv(&out.join("fit_statistics.csv")).len(), 2 * (1 + 3 * 2));
    assert!(csv(&out.join("evaluations.csv")).len() >= 2 * 7 * 16);
    assert_eq!(csv(&out.join("model_analysis.csv")).len(), 2 * 4 * 90);
    assert!(fs::read_to_string(out.join("reproduce.md"))
        .unwrap()
        .contains("--project"));
}

#[test]
fn restore_rejects_damaged_fold_and_ensemble_outputs_without_touching_user_files() {
    use sdmflow_desktop::project::restore;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let p = job(root);
    let out = root.join("integrity");
    execute(&p, &out).unwrap();
    fs::write(out.join("notes.md"), "field notes").unwrap();
    assert!(restore(&out).unwrap().is_some());
    for relative in [
        "folds/RUN1/GLM/predictions.csv",
        "ensembles/all/members.json",
        "ODMAP.csv",
        "catalog.json",
        "samples.csv",
    ] {
        let path = out.join(relative);
        let old = fs::read(&path).unwrap();
        fs::write(&path, "damaged").unwrap();
        assert!(restore(&out).is_err(), "{relative}");
        fs::write(&path, old).unwrap();
    }
    assert!(restore(&out).unwrap().is_some());
    assert_eq!(
        fs::read_to_string(out.join("notes.md")).unwrap(),
        "field notes"
    );
}
#[test]
fn scoring_keeps_values_for_rejected_candidates_and_cleans_failed_output() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = job(root);
    p.selection_metric = Some("user".into());
    p.user_scores.insert("PA1_RUN2_GLM".into(), 0.9);
    p.user_scores.insert("PA1_RUN1_GLM".into(), 0.3);
    p.score_threshold = Some(0.5);
    let out = root.join("filter");
    execute(&p, &out).unwrap();
    let report = read(out.join("ensembles/all/members.json"));
    let entries = report["selection"].as_array().unwrap();
    assert_eq!(entries[0]["score"], json!(0.3));
    assert_eq!(entries[0]["exclusion"], "threshold");
    assert_eq!(entries[1]["exclusion"], "unavailable");
    p.score_threshold = Some(1.);
    assert!(execute(&p, &root.join("none")).is_err());
    assert!(fs::read_dir(root).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".partial-")));
}

#[test]
fn reference_splits_are_reproducible_after_reopening_a_repeated_job() {
    for strategy in ["biomod_random", "biomod_kfold", "biomod_sample"] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut cfg = job(root);
        cfg.cv = strategy.into();
        cfg.cv_repetitions = 3;
        cfg.folds = 3;
        cfg.training_fraction = 0.7;
        cfg.models = vec!["GLM".into()];
        let out = root.join("repeated");
        execute(&cfg, &out).unwrap();
        let mask = |file: &Path| {
            let mut reader = csv::Reader::from_path(file).unwrap();
            let f = reader
                .headers()
                .unwrap()
                .iter()
                .position(|s| s == "fold")
                .unwrap();
            reader
                .records()
                .map(|r| r.unwrap()[f].to_string())
                .collect::<Vec<_>>()
        };
        let first = mask(&out.join("PA1_RUN1/samples.csv"));
        let second = out.join("PA1_RUN2");
        let split = mask(&second.join("samples.csv"));
        assert_ne!(first, split);
        let saved = Project::load(&second.join("project.json")).unwrap();
        let replay = root.join("again");
        execute(&saved, &replay).unwrap();
        assert_eq!(split, mask(&replay.join("samples.csv")));
    }
}

#[test]
fn scaling_is_calibration_only_and_excludes_sre() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = job(root);
    p.scale_models = true;
    p.prevalence = Some(0.27);
    p.weights = "balanced".into();
    let out = root.join("scaled");
    execute(&p, &out).unwrap();
    let index = csv(&out.join("fitted_models.csv"));
    assert_eq!(index.len(), 8);
    let run1 = index
        .iter()
        .find(|r| &r[0] == "GLM" && &r[1] == "RUN1")
        .unwrap();
    assert_eq!(&run1[2], "60");
    assert_eq!(&run1[3], "30");
    assert_eq!(&run1[5], "folds/RUN1/GLM/models.json");
    assert_eq!(&run1[6], "probit");
    assert_eq!(run1[10].parse::<f64>().unwrap(), 10.0);
    assert!(index
        .iter()
        .filter(|r| &r[0] == "SRE")
        .all(|r| &r[6] == "none" && r[7].is_empty()));
    let html = fs::read_to_string(out.join("report.html")).unwrap();
    assert!(html.contains("folds/RUN1/GLM/predictions.csv"));
    assert!(html.contains("Probit") && html.contains("已拟合模型"));
    let first = read(out.join("folds/RUN1/GLM/models.json"));
    assert_eq!(first["fits"][0]["kind"], "Calibrated");
    assert!(first["fits"][0]["curve"]["slope"].is_number());
    assert_eq!(
        read(out.join("folds/RUN1/SRE/models.json"))["fits"][0]["kind"],
        "SRE"
    );
    let raw = fs::read_to_string(&p.observations).unwrap();
    let mut modified = String::new();
    for row in raw.lines() {
        let mut cols: Vec<_> = row.split(',').collect();
        if cols[2] == "1" {
            cols[1] = if cols[1] == "0" { "1" } else { "0" };
        }
        modified.push_str(&cols.join(","));
        modified.push('\n');
    }
    p.observations = root.join("edited.csv");
    fs::write(&p.observations, modified).unwrap();
    let next = root.join("edited");
    execute(&p, &next).unwrap();
    assert_eq!(
        first["fits"],
        read(next.join("folds/RUN1/GLM/models.json"))["fits"]
    );
    p.weights = "user".into();
    assert!(execute(&p, &root.join("invalid")).is_err());
}

#[test]
fn reference_options_resolve_per_model_without_changing_user_overrides() {
    let p = Project {
        reference_options: true,
        ..Default::default()
    };
    let glm = p.options_for("GLM");
    assert_eq!(glm.formula, "quadratic");
    assert_eq!(glm.ridge, 0.);
    let rf = p.options_for("RF");
    assert_eq!((rf.tree.trees, rf.tree.mtry), (500, Some(1)));
    let boost = p.options_for("XGBOOST");
    assert_eq!((boost.tree.trees, boost.tree.depth), (4, 6));
    assert_eq!(p.tree.trees, 100);
    assert_eq!(p.ridge, 1.);
}

#[test]
fn cancel_in_progress_preserves_checked_fits_and_restarts_without_partial_results() {
    use sdmflow_desktop::project::run_with;
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut p = job(root);
    p.models = vec!["GLM".into(), "RF".into()];
    p.member_source = "full".into();
    p.selection_metric = None;
    p.selection_dataset = "auto".into();
    p.tree.trees = 32;
    p.tree.depth = 6;
    let mut text = String::from("species,response,fold,var_a,var_b\n");
    for i in 0..900 {
        text.push_str(&format!(
            "A,{},{},{},{}\n",
            (i * 7 % 23 < 11) as u8,
            1 + i % 5,
            i * 17 % 89,
            i * 37 % 101
        ));
    }
    fs::write(&p.observations, &text).unwrap();
    let output = root.join("retry");
    let progress = Progress::default();
    let clone = progress.clone();
    let settings = p.clone();
    let scratch = output.clone();
    let task = std::thread::spawn(move || {
        run_with(&settings, &scratch, &clone)
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    let deadline = Instant::now() + Duration::from_secs(45);
    let cache = root.join(".sdmflow-cache");
    loop {
        if task.is_finished() || Instant::now() > deadline {
            break;
        }
        if fs::read_dir(&cache).is_ok_and(|mut dirs| {
            dirs.any(|d| d.is_ok_and(|e| e.path().join("GLM-1.fold").is_file()))
        }) {
            progress.cancel();
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let error = task.join().unwrap().unwrap_err();
    assert!(error.contains("SDMFLOW_CANCELLED"), "{error}");
    assert!(!output.exists());
    assert!(fs::read_dir(root).unwrap().all(|d| !d
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".partial-")));
    execute(&p, &output).unwrap();
    let audit = read(output.join("audit.json"));
    assert!(audit["reused_folds"].as_u64().unwrap() >= 1);
    let cold = root.join("fresh");
    fs::create_dir(&cold).unwrap();
    let clean = cold.join("done");
    execute(&p, &clean).unwrap();
    assert_eq!(read(clean.join("audit.json"))["reused_folds"], 0);
    for artifact in [
        "metrics.json",
        "models.json",
        "samples.csv",
        "fitted_models.csv",
    ] {
        assert_eq!(
            fs::read(output.join(artifact)).unwrap(),
            fs::read(clean.join(artifact)).unwrap()
        );
    }
    assert_eq!(fs::read_to_string(&p.observations).unwrap(), text);
}

#[test]
fn bigboss_presets_do_not_modify_manual_settings() {
    let mut p = Project::default();
    p.bigboss_options = true;
    p.tree.trees = 85;
    p.table_columns = vec!["a".into(), "b".into()];
    let rf = p.options_for("RF");
    assert_eq!(
        (rf.tree.trees, rf.tree.mtry, rf.tree.min_leaf),
        (500, Some(2), 5)
    );
    let x = p.options_for("XGBOOST");
    assert_eq!((x.tree.trees, x.tree.depth, x.tree.shrinkage), (4, 2, 1.));
    let c = p.options_for("CTA").tree;
    assert_eq!(
        (
            c.cta_depth,
            c.cta_min_split,
            c.cta_min_leaf,
            c.cta_xval,
            c.cta_cp
        ),
        (10, 5, 5, 5, 0.001)
    );
    let g = p.options_for("GBM").tree;
    assert_eq!(
        (
            g.trees,
            g.gbm_depth,
            g.gbm_min_leaf,
            g.gbm_shrinkage,
            g.gbm_cv_folds
        ),
        (2500, 7, 5, 0.001, 3)
    );
    assert_eq!(p.options_for("MARS").parameters.mars_penalty, 2.);
    assert_eq!(p.options_for("GLM").ridge, 0.);
    assert_eq!(p.options_for("SRE").sre_quantile, 0.025);
    assert_eq!(p.tree.trees, 85);
    assert_eq!(p.tree.gbm_cv_folds, 0);
    p.table_columns.pop();
    assert_eq!(p.options_for("RFd").tree.mtry, Some(1));
}

#[test]
fn random_forest_votes_are_traceable_before_calibration() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = job(root);
    p.reference_options = true;
    p.models = vec!["RF".into(), "RFd".into()];
    p.scale_models = true;
    p.selection_dataset = "auto".into();
    p.em_by = "PA+run".into();
    p.member_source = "full".into();
    p.selection_metric = None;
    p.score_threshold = None;
    p.importance_reps = 0;
    let out = root.join("forest");
    execute(&p, &out).unwrap();
    for name in ["RF", "RFd"] {
        let path = out.join(format!("{name}_votes.csv"));
        let mut reader = csv::Reader::from_path(&path).unwrap();
        let headers = reader.headers().unwrap().clone();
        let idx = |field: &str| headers.iter().position(|s| s == field).unwrap();
        let mut n = 0;
        for line in reader.records() {
            let line = line.unwrap();
            let points = |col: &str| line[idx(col)].parse::<usize>().unwrap();
            assert_eq!(points("votes_0") + points("votes_1"), 500);
            assert_eq!(
                line[idx("raw_probability")].parse::<f64>().unwrap(),
                points("votes_1") as f64 / 500.
            );
            n += 1;
        }
        assert!(n > 0);
        assert!(out
            .join(format!("folds/RUN1/{name}/{name}_votes.csv"))
            .is_file());
    }
    assert!(fs::read_to_string(out.join("report.html"))
        .unwrap()
        .contains("RFd_votes.csv"));
    fs::write(out.join("RF_votes.csv"), "changed").unwrap();
    assert!(sdmflow_desktop::project::restore(&out).is_err());
}

#[test]
fn dnn_recipe_is_local_and_does_not_mutate_manual_hyperparameters() {
    let mut p = Project::default();
    p.dnn_recipe = "cito_lower".into();
    let network = p.options_for("DNN");
    assert_eq!(network.parameters.dnn_activation, "selu");
    assert_eq!(network.parameters.dnn_optimizer, "sgd");
    assert_eq!(network.parameters.dnn_layers, [50, 50]);
    assert!(network.parameters.torch_cpu && network.parameters.dnn_sample_sd);
    assert_eq!(network.parameters.learning_rate, 0.001);
    assert_eq!(network.parameters.batch_size(true, 1604), 160);
    assert_eq!(network.parameters.batch_size(true, 1606), 161);
    assert_eq!(network.parameters.epochs, Some(100));
    assert_eq!(p.options_for("ANN").parameters.learning_rate, 0.01);
    assert_eq!(p.parameters.dnn_layers, [16, 8]);
    p.reference_options = true;
    p.dnn_recipe = "selu_adam".into();
    p.parameters.batch = 43;
    let chosen = p.options_for("DNN");
    assert_eq!(chosen.parameters.dnn_activation, "selu");
    assert_eq!(chosen.parameters.dnn_optimizer, "adam");
    assert_eq!(chosen.parameters.batch_size(true, 1606), 43);
    assert_eq!(p.options_for("RF").tree.trees, 500);
    p.dnn_recipe = "cito_default".into();
    assert_eq!(p.options_for("DNN").parameters.learning_rate, 0.01);
}

#[test]
fn cito_is_fixed_while_other_models_tune() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = job(tmp.path());
    p.reference_options = true;
    p.dnn_recipe = "cito_lower".into();
    p.tune = true;
    p.models = vec!["GLM".into(), "DNN".into()];
    p.grid.insert("DNN".into(), vec![3., 4.]);
    p.grid.insert("GLM".into(), vec![0.25, 0.5]);
    p.weights = "balanced".into();
    p.selection_dataset = "auto".into();
    p.selection_metric = None;
    p.member_source = "full".into();
    p.em_by = "PA+run".into();
    let d = p.options_for("DNN");
    assert_eq!(d.prevalence, Some(0.5));
    assert!(!d.tune);
    assert!(p.options_for("GLM").tune);
    let out = tmp.path().join("mixed");
    execute(&p, &out).unwrap();
    let scores = read(out.join("metrics.json"));
    assert_eq!(scores["GLM"]["tuning"].as_array().unwrap().len(), 4);
    assert_eq!(scores["DNN"]["tuning"], json!([]));
    for entry in scores["DNN"]["folds"]
        .as_array()
        .unwrap()
        .iter()
        .chain(std::iter::once(&scores["DNN"]))
    {
        assert_eq!(
            entry["effective_settings"]["parameters"]["dnn_layers"],
            json!([50, 50])
        );
        assert_eq!(entry["effective_settings"]["prevalence"], 0.5);
    }
    for file in ["ODMAP.csv", "reproduce.md", "report.md", "report.html"] {
        assert!(
            fs::read_to_string(out.join(file))
                .unwrap()
                .contains("cito_lower"),
            "{file}"
        );
    }
    p.dnn_recipe = "selu_sgd".into();
    assert!(p.options_for("DNN").tune);
}
#[test]
fn divergent_network_leaves_no_published_results() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = job(tmp.path());
    p.models = vec!["DNN".into()];
    p.dnn_recipe = "cito_default".into();
    p.response = "abundance".into();
    p.selection_dataset = "auto".into();
    p.selection_metric = None;
    p.member_source = "full".into();
    p.em_by = "PA+run".into();
    let input = fs::read_to_string(&p.observations)
        .unwrap()
        .replace("A,1,", "A,1e30,");
    fs::write(&p.observations, &input).unwrap();
    let dest = tmp.path().join("rejected");
    let err = execute(&p, &dest).err().expect("divergence must fail");
    assert!(err.to_string().contains("SDMFLOW_NET_DIVERGED"), "{err}");
    assert!(!dest.exists());
    assert!(fs::read_dir(tmp.path()).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".partial")));
    assert_eq!(fs::read_to_string(&p.observations).unwrap(), input);
}
