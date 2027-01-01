use sdmflow_desktop::project::{enmeval, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn fixture(d: &Path, opts: Value) -> Project {
    let path = d.join("observations.csv");
    let mut csv = String::from("species,lon,lat,a,b,presence,fold\n");
    for i in 0..120 {
        let hit = i % 3 == 0;
        let x = (i * 37 % 131) as f64 / 120. + if hit { 0.2 } else { 0. };
        let y = (i * 17 % 89) as f64 / 100.;
        let group = if hit { (i / 3) % 4 + 1 } else { 0 };
        csv.push_str(&format!(
            "demo,{},{},{x},{y},{},{}\n",
            90. + i as f64 * 0.02,
            40. + y,
            u8::from(hit),
            group
        ));
    }
    fs::write(&path, csv).unwrap();
    serde_json::from_value(
        json!({"observations":path,"response":"binary","table_columns":["a","b"],"enmeval":opts}),
    )
    .unwrap()
}
fn read(d: &Path, name: &str) -> Value {
    serde_json::from_slice(&fs::read(d.join(name)).unwrap()).unwrap()
}
fn nrows(d: &Path, name: &str) -> usize {
    csv::Reader::from_path(d.join(name))
        .unwrap()
        .records()
        .map(|r| r.unwrap())
        .collect::<Vec<_>>()
        .len()
}
#[test]
fn true_fold_fits_use_shared_background_and_export_a_reloadable_model() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let out = d.join("run");
    let p = fixture(
        d,
        json!({"algorithm":"bioclim","partitions":"user","mess":true,"null_iterations":4}),
    );
    enmeval::run(&p, &out, &Progress::default()).unwrap();
    let result = read(&out, "enmeval.json");
    assert_eq!(result["algorithm"], "bioclim");
    assert_eq!(result["folds"], 4);
    assert_eq!(result["candidates"][0]["auc_val"]["valid"], 4);
    assert!(result["candidates"][0]["aicc"].is_null());
    assert_eq!(nrows(&out, "results_partitions.csv"), 4);
    assert_eq!(nrows(&out, "groups.csv"), 120);
    assert_eq!(nrows(&out, "heldout.csv"), 40);
    assert_eq!(nrows(&out, "null_iterations.csv"), 4);
    assert_eq!(nrows(&out, "null_partitions.csv"), 16);
    assert!(out.join("audit.json").is_file() && out.join("rmm.json").is_file());
    let fit = enmeval::load_model(&out, 1).unwrap();
    assert!(fit.predict(&[0.5, 0.6]).unwrap().is_finite());
    assert!(fit.predict(&[0.5]).is_err());
    fs::write(out.join("models/ENM001.json"), b"{}").unwrap();
    assert!(enmeval::load_model(&out, 1).is_err());
}
#[test]
fn maxnet_cartesian_grid_scores_raw_likelihood_and_preserves_candidate_ids() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let out = d.join("grid");
    let p = fixture(
        d,
        json!({"algorithm":"maxnet","partitions":"randomkfold","kfolds":3,"fc":["L","LQ"],"rm":[1.0,2.0],"rank_by":"aicc","overlap":true}),
    );
    enmeval::run(&p, &out, &Progress::default()).unwrap();
    let result = read(&out, "enmeval.json");
    let entries = result["candidates"].as_array().unwrap();
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0]["id"], 1);
    assert_eq!(entries[1]["fc"], "LQ");
    assert_eq!(entries[1]["rm"], 1.);
    let mut w = 0.;
    for candidate in entries {
        assert!(candidate["aicc"].as_f64().unwrap().is_finite());
        assert_eq!(candidate["auc_val"]["valid"], 3);
        w += candidate["weight"].as_f64().unwrap();
    }
    assert!((w - 1.).abs() < 1e-10);
    assert_eq!(nrows(&out, "results.csv"), 4);
    assert_eq!(nrows(&out, "results_partitions.csv"), 12);
    assert_eq!(nrows(&out, "heldout.csv"), 160);
    assert_eq!(nrows(&out, "overlap.csv"), 6);
}
#[test]
fn external_presence_only_test_has_no_training_leakage() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let out = d.join("test");
    let mut p = fixture(d, json!({"algorithm":"bioclim","partitions":"testing"}));
    let eval = d.join("test.csv");
    p.evaluation = Some(eval.clone());
    fs::write(
        &eval,
        "species,lon,lat,a,b\ndemo,93,40,2,0.2\ndemo,94,41,0.1,0.6\n",
    )
    .unwrap();
    enmeval::run(&p, &out, &Progress::default()).unwrap();
    assert_eq!(nrows(&out, "heldout.csv"), 2);
    let r = read(&out, "enmeval.json");
    assert_eq!(r["candidates"][0]["auc_val"]["n"], 1);
    assert!(r["candidates"][0]["auc_val"]["sd"].is_null());
    fs::write(eval, "species,lon,lat,a,b\ndemo,90,40,0.2,0\n").unwrap();
    let err = enmeval::run(&p, &d.join("leak"), &Progress::default())
        .unwrap_err()
        .to_string();
    assert!(err.contains("OVERLAP"), "{err}");
}
#[test]
fn rejects_ambiguous_settings_and_cancels_before_publishing() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let out = d.join("run");
    for option in [
        json!({"partitions":"checkerboard1"}),
        json!({"algorithm":"nonsense"}),
        json!({"partitions":"none","rm":[-1.]}),
        json!({"partitions":"testing"}),
        json!({"partitions":"jackknife","validation_bg":"partition"}),
        json!({"partitions":"user","validation_bg":"partition"}),
        json!({"partitions":"none","fc":["L","L"]}),
        json!({"partitions":"none","aicc_domain":"raster"}),
        json!({"partitions":"none","clamp_left":["absent"]}),
        json!({"partitions":"none","fc":["TL"]}),
    ] {
        let p = fixture(d, option.clone());
        assert!(
            enmeval::run(&p, &out, &Progress::default()).is_err(),
            "{option}"
        );
        assert!(!out.exists());
    }
    let progress = Progress::default();
    progress.cancel();
    let p = fixture(d, json!({"algorithm":"bioclim","partitions":"none"}));
    assert!(enmeval::run(&p, &out, &progress)
        .unwrap_err()
        .to_string()
        .contains("CANCEL"));
    assert!(!out.exists());
}

#[test]
fn environmental_similarity_is_held_region_referenced_and_histograms_account_for_every_site() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let target = root.join("spatial");
    let p = fixture(
        root,
        json!({"algorithm":"bioclim","partitions":"user","mess":true,"curve_type":2,"curve_expansion":0.025}),
    );
    enmeval::run(&p, &target, &Progress::default()).unwrap();
    let r = read(&target, "enmeval.json");
    assert_eq!(r["env_similarity"]["status"], "ok");
    assert_eq!(nrows(&target, "env_similarity.csv"), 440);
    for g in r["env_similarity"]["groups"].as_array().unwrap() {
        assert_eq!(g["n"], 110);
        assert_eq!(g["reference_n"], 10);
        assert_eq!(
            g["bins"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["count"].as_u64().unwrap())
                .sum::<u64>(),
            110
        );
    }
    assert_eq!(nrows(&target, "curves.csv"), 204);
    assert!(target.join("environment_density.csv").is_file());
}
#[test]
fn missing_environment_is_explicit_in_the_exclusion_log_and_keeps_source_positions() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let target = root.join("removed");
    let p = fixture(root, json!({"algorithm":"bioclim","partitions":"none"}));
    let mut data = fs::read_to_string(&p.observations).unwrap();
    data.push_str("demo,93,43,NA,5,1,0\ndemo,94,41,3,,0,0\n");
    fs::write(&p.observations, data).unwrap();
    enmeval::run(&p, &target, &Progress::default()).unwrap();
    assert_eq!(nrows(&target, "excluded.csv"), 2);
    assert_eq!(nrows(&target, "groups.csv"), 120);
    assert_eq!(nrows(&target, "current/predictions.csv"), 122);
    let predictions = fs::read_to_string(target.join("current/predictions.csv")).unwrap();
    assert!(predictions.ends_with("122,\n123,\n"));
    let mut strict = p;
    strict.enmeval.as_mut().unwrap().na_rm = false;
    assert!(enmeval::run(&strict, &root.join("fail"), &Progress::default()).is_err());
}
#[test]
fn archived_models_project_a_new_table_without_original_inputs_and_portable_restores() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let target = root.join("original");
    let p = fixture(
        root,
        json!({"algorithm":"maxnet","partitions":"none","fc":["L","LQ"]}),
    );
    let progress = Progress::default();
    enmeval::run(&p, &target, &progress).unwrap();
    let bundle = root.join("portable");
    sdmflow_desktop::project::export_portable(&target, &bundle, &progress).unwrap();
    fs::remove_file(&p.observations).unwrap();
    let nested = sdmflow_desktop::project::restore(&bundle).unwrap().unwrap();
    assert_eq!(nested.presences, 40);
    let future = root.join("future.csv");
    fs::write(&future, "b,a\n0.2,0.3\n0.4,0.5\n").unwrap();
    let mut q = Project {
        layers: vec![future],
        projection_members: vec!["ENM002".into()],
        ..Default::default()
    };
    let replay = root.join("out");
    enmeval::replay(&target, &q, &replay, &progress).unwrap();
    let data = fs::read_to_string(replay.join("current/predictions.csv")).unwrap();
    assert_eq!(data.lines().next().unwrap(), "source_row,ENM002");
    assert_eq!(read(&replay, "enmeval.json")["replay"], true);
    let fit = enmeval::load_model(&bundle, 2).unwrap();
    let value = data
        .lines()
        .nth(1)
        .unwrap()
        .split(',')
        .nth(1)
        .unwrap()
        .parse::<f64>()
        .unwrap();
    assert!((value - fit.predict(&[0.3, 0.2]).unwrap()).abs() < 1e-12);
    let mut extra = q.clone();
    extra
        .scenarios
        .insert("extra".into(), std::mem::take(&mut extra.layers));
    let new_dir = root.join("scenario-only");
    enmeval::replay(&target, &extra, &new_dir, &progress).unwrap();
    assert_eq!(
        fs::read_to_string(new_dir.join("extra/predictions.csv")).unwrap(),
        data
    );
    assert!(!new_dir.join("current").exists());
    q.projection_members = vec!["ENM501".into()];
    assert!(enmeval::replay(&target, &q, &root.join("bad"), &progress).is_err());
    q.projection_members.clear();
    fs::write(target.join("models/ENM002.json"), b"{}").unwrap();
    assert!(enmeval::replay(&target, &q, &root.join("tampered"), &progress).is_err());
}

#[test]
fn separate_presence_background_files_and_an_explicit_taxon_roundtrip_in_parallel() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let source = fixture(
        root,
        json!({"algorithm":"maxnet","partitions":"randomkfold","kfolds":4,"fc":["L","LQ"],"rm":[1.,2.]}),
    );
    let mut source = source;
    source.enmeval.as_mut().unwrap().overlap = true;
    let single = root.join("merged");
    let progress = Progress::default();
    enmeval::run(&source, &single, &progress).unwrap();
    let mut tables = ["lon,lat,a,b\n".to_owned(), "lon,lat,a,b\n".to_owned()];
    for row in csv::Reader::from_path(&source.observations)
        .unwrap()
        .records()
    {
        let row = row.unwrap();
        let which = usize::from(&row[5] == "0");
        tables[which].push_str(&format!(
            "{},{},{},{}\n",
            &row[1], &row[2], &row[3], &row[4]
        ));
    }
    let path = root.join("occs.csv");
    let bg = root.join("background.csv");
    fs::write(&path, &tables[0]).unwrap();
    fs::write(&bg, &tables[1]).unwrap();
    let mut config = serde_json::to_value(&source).unwrap();
    config["observations"] = json!(path);
    config["workers"] = json!(3);
    config["enmeval"]["background_file"] = json!(bg);
    config["enmeval"]["taxon"] = json!("demo");
    let p: Project = serde_json::from_value(config).unwrap();
    let combined = root.join("parallel");
    enmeval::run(&p, &combined, &progress).unwrap();
    let summary = read(&combined, "enmeval.json");
    assert_eq!(summary["execution"]["requested"], 3);
    assert_eq!(summary["execution"]["candidates"], 4);
    assert_eq!(summary["occurrences"], 40);
    assert_eq!(summary["background"], 80);
    for file in [
        "results.csv",
        "results_partitions.csv",
        "predictions_background.csv",
        "coefficients.csv",
    ] {
        assert_eq!(
            fs::read(single.join(file)).unwrap(),
            fs::read(combined.join(file)).unwrap(),
            "{file}"
        );
    }
    assert_eq!(
        fs::read(single.join("overlap.csv")).unwrap(),
        fs::read(combined.join("overlap.csv")).unwrap()
    );
    let portable = root.join("portable");
    sdmflow_desktop::project::export_portable(&combined, &portable, &progress).unwrap();
    fs::remove_file(&bg).unwrap();
    let relocated = Project::load_for_preparation(&portable.join("project.json")).unwrap();
    let target = root.join("relocated");
    enmeval::run(&relocated, &target, &progress).unwrap();
    assert_eq!(
        fs::read(target.join("results.csv")).unwrap(),
        fs::read(combined.join("results.csv")).unwrap()
    );
    fs::write(bg, "lon,lat,a,b,species\n97,16,1,2,other\n").unwrap();
    let message = enmeval::run(&p, &root.join("mismatched"), &progress)
        .unwrap_err()
        .to_string();
    assert!(message.contains("SPECIES"), "{message}");
}

#[test]
fn removed_last_user_partition_cannot_silently_shrink_the_design() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let out = root.join("bad-grps");
    let p = fixture(root, json!({"algorithm":"bioclim","partitions":"user"}));
    let mut rows = fs::read_to_string(&p.observations)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect::<Vec<_>>();
    for row in rows.iter_mut().skip(1).filter(|r| r.ends_with(",1,4")) {
        let mut values = row.split(',').collect::<Vec<_>>();
        values[3] = "NA";
        *row = values.join(",");
    }
    fs::write(&p.observations, rows.join("\n")).unwrap();
    let error = enmeval::run(&p, &out, &Progress::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("GROUP"), "{error}");
    assert!(!out.exists());
}
#[test]
fn metadata_does_not_retain_absolute_input_paths() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut p = fixture(root, json!({"algorithm":"bioclim","partitions":"none"}));
    let f = root.join("confidential-background.csv");
    let data = fs::read_to_string(&p.observations).unwrap();
    let select = |y: &str| {
        data.lines()
            .enumerate()
            .filter_map(|(i, r)| (i == 0 || r.split(',').nth(5) == Some(y)).then_some(r))
            .collect::<Vec<_>>()
            .join("\n")
    };
    fs::write(&p.observations, select("1")).unwrap();
    fs::write(&f, select("0")).unwrap();
    p.enmeval.as_mut().unwrap().background_file = Some(f);
    let out = root.join("run");
    enmeval::run(&p, &out, &Progress::default()).unwrap();
    let rmm = fs::read_to_string(out.join("rmm.json")).unwrap();
    assert!(!rmm.contains("confidential-background") && !rmm.contains(root.to_str().unwrap()));
}

#[test]
fn external_user_groups_score_only_the_held_sites_without_altering_any_model() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut p = fixture(
        root,
        json!({"algorithm":"maxnet","fc":["L"],"partitions":"user"}),
    );
    let plain = root.join("standard");
    enmeval::run(&p, &plain, &Progress::default()).unwrap();
    let tests = root.join("custom.csv");
    let mut text = "species,lon,lat,a,b,fold\n".to_owned();
    for i in 0..12 {
        text.push_str(&format!(
            "demo,{},43,{},{},{}\n",
            100 + i,
            (i + 1) as f64 / 10.,
            (i + 3) as f64 / 14.,
            1 + i % 4
        ));
    }
    fs::write(&tests, &text).unwrap();
    p.evaluation = Some(tests.clone());
    let out = root.join("external");
    enmeval::run(&p, &out, &Progress::default()).unwrap();
    assert_eq!(nrows(&out, "heldout.csv"), 12);
    assert_eq!(
        read(&out, "enmeval.json")["validation_source"],
        "independent_groups"
    );
    let rows = csv::Reader::from_path(out.join("results_partitions.csv"))
        .unwrap()
        .records()
        .map(|r| r.unwrap())
        .collect::<Vec<_>>();
    assert!(rows.iter().all(|row| &row[2] == "30" && &row[3] == "3"));
    assert_eq!(
        fs::read(plain.join("models/ENM001.json")).unwrap(),
        fs::read(out.join("models/ENM001.json")).unwrap()
    );
    fs::write(&tests, text.replace(",4\n", ",3\n")).unwrap();
    let msg = enmeval::run(&p, &root.join("bad"), &Progress::default())
        .unwrap_err()
        .to_string();
    assert!(msg.contains("GROUP"), "{msg}");
}
