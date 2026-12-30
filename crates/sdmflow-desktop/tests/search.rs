use sdmflow_desktop::project::{execute, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn sample(root: &Path, invert_first_fold: bool) -> Value {
    let mut csv = String::from("species,response,fold,var_t,var_r\n");
    for i in 0..84 {
        let fold = i % 3 + 1;
        let label = (i % 7 > 3) ^ (fold == 1 && invert_first_fold);
        csv.push_str(&format!(
            "sp,{},{fold},{},{}\n",
            u8::from(label),
            i % 7,
            i % 11
        ));
    }
    let file = root.join("records.csv");
    fs::write(&file, csv).unwrap();
    json!({
        "observations":file, "models":["GLM"], "response":"binary", "cv":"user",
        "table_columns":["var_t","var_r"],"weights":"uniform","tune":true,
        "importance_reps":0, "seed":42,
        "search":{"GLM":{"axes":{"ridge":[0.1,1.0],"formula":["simple","quadratic"]},"budget":4,"folds":2}}
    })
}

fn run(cfg: Value, root: &Path, name: &str) -> Value {
    let p: Project = serde_json::from_value(cfg).unwrap();
    let out = root.join(name);
    execute(&p, &out).unwrap();
    serde_json::from_slice(&fs::read(out.join("metrics.json")).unwrap()).unwrap()
}

#[test]
fn joint_glm_candidates_are_fitted_on_outer_training_rows_only() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let first = run(sample(dir, false), dir, "first");
    let other = run(sample(dir, true), dir, "changed");
    let tuning = &first["GLM"]["tuning"][0];
    assert_eq!(tuning["n_train"], 56);
    assert_eq!(tuning["folds"], 2);
    let candidates = tuning["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 4);
    for formula in ["simple", "quadratic"] {
        for ridge in [0.1, 1.0] {
            let tested = candidates
                .iter()
                .find(|c| c["value"] == json!({"ridge":ridge,"formula":formula}))
                .unwrap();
            assert!(tested["score"].is_number());
        }
    }
    let selected = &tuning["chosen"];
    let effective = &first["GLM"]["folds"][0]["effective_settings"];
    assert_eq!(selected["ridge"], effective["ridge"]);
    assert_eq!(selected["formula"], effective["formula"]);
    assert_eq!(tuning, &other["GLM"]["tuning"][0]);
}

#[test]
fn reference_forest_votes_and_reloaded_folds_use_the_chosen_tree_count() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = sample(tmp.path(), false);
    cfg["models"] = json!(["RF", "RFd"]);
    cfg["tree"] = json!({"rf_reference":true,"trees":20});
    let space = json!({"axes":{"mtry":[1,2],"trees":[3,5]},"folds":2,"budget":4});
    cfg["search"] = json!({"RF":space,"RFd":space});
    let metric = run(cfg.clone(), tmp.path(), "first");
    for name in ["RF", "RFd"] {
        for trial in metric[name]["tuning"].as_array().unwrap() {
            let holdout = trial["holdout"].as_u64().unwrap() as usize;
            let n = trial["chosen"]["trees"].as_u64().unwrap();
            assert!([3, 5].contains(&n));
            if holdout == 0 {
                continue;
            }
            let info = &metric[name]["folds"][holdout - 1];
            assert_eq!(info["forest"]["trees"], n);
            assert_eq!(info["base_settings"]["tree"]["trees"], 20);
            let votes = tmp
                .path()
                .join(format!("first/folds/RUN{holdout}/{name}/{name}_votes.csv"));
            for record in csv::Reader::from_path(votes).unwrap().records() {
                let row = record.unwrap();
                assert_eq!(
                    row[5].parse::<u64>().unwrap() + row[6].parse::<u64>().unwrap(),
                    n
                );
            }
        }
    }
    let cached = run(cfg, tmp.path(), "repeat");
    assert_eq!(metric, cached);
}

#[test]
fn joint_tree_axes_and_nn_candidates_survive_archive_review() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = sample(tmp.path(), false);
    cfg["models"] = json!(["CTA", "GBM", "XGBOOST", "DNN"]);
    cfg["tree"] = json!({"trees":4,"cta_xval":0});
    cfg["parameters"] = json!({"epochs":3,"dnn_layers":[4,2]});
    cfg["search"] = json!({
        "CTA":{"axes":{"cta_depth":[2,4],"cta_cp":[0.01,0.1]},"folds":2,"budget":4},
        "GBM":{"axes":{"gbm_depth":[1,2],"gbm_shrinkage":[0.02,0.05]},"folds":2,"budget":4},
        "XGBOOST":{"axes":{"depth":[1,2],"lambda":[0.2,0.5]},"folds":2,"budget":4},
        "DNN":{"axes":{"dnn_layers":[[3,2],[5,3]],"learning_rate":[0.02,0.04]},"folds":2,"budget":4}
    });
    let output = run(cfg, tmp.path(), "tuned");
    for name in ["CTA", "GBM", "XGBOOST", "DNN"] {
        let record = &output[name]["tuning"][0];
        let target = if name == "DNN" { "parameters" } else { "tree" };
        assert_eq!(record["candidates"].as_array().unwrap().len(), 4);
        for (key, value) in record["chosen"].as_object().unwrap() {
            assert_eq!(
                &output[name]["folds"][0]["effective_settings"][target][key],
                value
            );
        }
    }
}

#[test]
fn budget_and_fold_scores_are_auditable_without_scanning_the_whole_grid() {
    let temp = tempfile::tempdir().unwrap();
    let mut cfg = sample(temp.path(), false);
    cfg["search"]["GLM"]["axes"]["interactions"] = json!([0, 1]);
    cfg["search"]["GLM"]["budget"] = json!(3);
    let result = run(cfg, temp.path(), "result");
    let tuning = &result["GLM"]["tuning"][0];
    assert_eq!(tuning["search"]["combinations"], 8);
    assert_eq!(tuning["search"]["budget"], 3);
    assert_eq!(tuning["search"]["attempted"], 3);
    assert_eq!(tuning["search"]["skipped"], 5);
    assert_eq!(tuning["search"]["direction"], "maximize");
    assert_eq!(tuning["search"]["split_seed"], 73);
    assert_eq!(tuning["search"]["inner_strategy"], "stratified_kfold");
    assert_eq!(tuning["search"]["failed"], 0);
    assert_eq!(tuning["search"]["fit_budget"], 6);
    let mut seen = std::collections::BTreeSet::new();
    for candidate in tuning["candidates"].as_array().unwrap() {
        assert!(seen.insert(candidate["value"].to_string()));
        let inner = candidate["inner"].as_array().unwrap();
        assert_eq!(inner.len(), 2);
        assert_eq!(
            inner
                .iter()
                .map(|x| x["validation"].as_u64().unwrap())
                .sum::<u64>(),
            56
        );
        assert!(inner.iter().all(|x| x["score"].is_number()));
    }
    assert_eq!(seen.len(), 3);
    for file in ["report.md", "report.html"] {
        let text = fs::read_to_string(temp.path().join("result").join(file)).unwrap();
        assert!(
            text.contains("联合调参") && text.contains("formula") && text.contains("interactions")
        );
    }
}

#[test]
fn malformed_axes_and_colliding_single_grids_never_publish_results() {
    let temp = tempfile::tempdir().unwrap();
    for (key, invalid) in [
        ("budget", json!(0)),
        ("budget", json!(65)),
        ("folds", json!(1)),
        ("folds", json!(11)),
        ("axes", json!({})),
        ("axes", json!({"ridge":[0.1,0.1]})),
        ("axes", json!({"ridge":[1,1.0]})),
        ("axes", json!({"formula":["simple","<x>"]})),
        ("axes", json!({"ridge":[1.0,-0.01]})),
        ("axes", json!({"interactions":[0,1.5]})),
        ("axes", json!({"trees":[2,4]})),
    ] {
        let mut cfg = sample(temp.path(), false);
        cfg["search"]["GLM"][key] = invalid;
        let p: Project = serde_json::from_value(cfg).unwrap();
        let out = temp.path().join("invalid");
        let error = execute(&p, &out).unwrap_err().to_string();
        assert!(error.contains("SDMFLOW_TUNING_"), "{error}");
        assert!(!out.exists());
    }
    let mut cfg = sample(temp.path(), false);
    cfg["grid"] = json!({"GLM":[0.1,1.0]});
    let p: Project = serde_json::from_value(cfg).unwrap();
    let error = execute(&p, &temp.path().join("conflict")).unwrap_err();
    assert!(error.to_string().contains("SDMFLOW_TUNING_SEARCH"));
}

fn spatial_formula(dir: &Path, strategy: &str, groups: usize, flip: &[usize]) -> Value {
    let path = dir.join("spatial.csv");
    let mut csv = String::from("species,response,lon,lat,u,w,site\n");
    for i in 0..groups * 2 {
        let unit = i / 2;
        // Removing the first block would move the grid origin through later paired sites.
        let offset = if unit == 0 {
            0.
        } else {
            10. - unit as f64 * 0.25
        };
        let km = 20. * unit as f64 + offset + 1.75 * (i % 2) as f64;
        let lon = 100. + km / (6378.137 * std::f64::consts::PI / 180.);
        let y = (i % 2) ^ usize::from(flip.contains(&(i + 2)));
        csv.push_str(&format!(
            "sp,{y},{lon},0,{},{},site{unit:02}\n",
            i % 7,
            i % 11
        ));
    }
    fs::write(&path, csv).unwrap();
    let mut cfg = json!({
        "observations":path, "response":"binary", "table_columns":["u","w"],
        "models":["GLM"], "cv":strategy,"folds":4,"seed":42,
        "weights":"uniform","tune":true,"importance_reps":0,
        "search":{"GLM":{"axes":{"ridge":[0.1,1.0],"formula":["simple","quadratic"]},"budget":4,"folds":3}}
    });
    if strategy == "grid" {
        cfg["cv_block_km"] = json!(20.);
    } else {
        cfg["cv_group"] = json!("site");
    }
    cfg
}

fn spatial_check(strategy: &str) {
    use std::collections::{BTreeMap, BTreeSet};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cfg = spatial_formula(root, strategy, 12, &[]);
    let first = run(cfg.clone(), root, "first");
    let replay = run(cfg, root, "cached");
    let mut held = BTreeMap::new();
    for r in csv::Reader::from_path(root.join("first/cv_roles.csv"))
        .unwrap()
        .records()
    {
        let row = r.unwrap();
        if &row[3] == "validation" {
            held.insert(
                row[1].parse::<usize>().unwrap(),
                row[2].parse::<u64>().unwrap(),
            );
        }
    }
    assert_eq!(held.len(), 24);
    let trials = first["GLM"]["tuning"].as_array().unwrap();
    assert_eq!(trials.len(), 5);
    assert_eq!(first["GLM"]["tuning"], replay["GLM"]["tuning"]);
    for trial in trials {
        let outer = trial["holdout"].as_u64().unwrap();
        assert_eq!(trial["search"]["inner_strategy"], strategy);
        let file = trial["inner_assignment"]["csv"].as_str().unwrap();
        let source = root.join("first").join(file);
        assert_eq!(
            fs::read(&source).unwrap(),
            fs::read(root.join("cached").join(file)).unwrap()
        );
        let mut visited = BTreeSet::new();
        let mut members = BTreeMap::new();
        let mut inner_folds = BTreeSet::new();
        for row in csv::Reader::from_path(source).unwrap().records() {
            let r = row.unwrap();
            let id = r[1].parse::<usize>().unwrap();
            assert!(visited.insert(id));
            assert_ne!(held[&id], outer);
            let site = (id - 2) / 2;
            let unit = r[2].parse::<usize>().unwrap();
            let inner = r[3].parse::<usize>().unwrap();
            assert!((1..=3).contains(&inner));
            inner_folds.insert(inner);
            if let Some(prior) = members.insert(site, (unit, inner)) {
                assert_eq!(prior, (unit, inner), "split spatial unit {site}");
            }
        }
        assert_eq!(inner_folds.len(), 3);
        let expected = held
            .iter()
            .filter(|(_, f)| **f != outer)
            .map(|(i, _)| *i)
            .collect::<BTreeSet<_>>();
        assert_eq!(visited, expected);
        assert_eq!(visited.len(), members.len() * 2);
    }
    let flip = held
        .iter()
        .filter(|(_, f)| **f == 1)
        .map(|(i, _)| *i)
        .collect::<Vec<_>>();
    let changed = run(spatial_formula(root, strategy, 12, &flip), root, "changed");
    assert_eq!(first["GLM"]["tuning"][0], changed["GLM"]["tuning"][0]);
}

#[test]
fn nested_group_cv_preserves_source_sites_and_outer_label_isolation() {
    spatial_check("group");
}

#[test]
fn nested_grid_cv_cannot_reanchor_at_the_first_remaining_training_row() {
    spatial_check("grid");
}

#[test]
fn too_few_disjoint_inner_groups_are_never_replaced_by_random_folds() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = spatial_formula(tmp.path(), "group", 4, &[]);
    cfg["search"]["GLM"]["folds"] = json!(4);
    let p: Project = serde_json::from_value(cfg).unwrap();
    let out = tmp.path().join("bad");
    let reason = execute(&p, &out).unwrap_err().to_string();
    assert!(reason.contains("SDMFLOW_TUNING_GROUP_COUNT"), "{reason}");
    assert!(!out.exists());
}

#[test]
fn one_coordinate_cannot_have_two_different_site_labels_in_nested_cv() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = spatial_formula(tmp.path(), "group", 12, &[]);
    let path = tmp.path().join("spatial.csv");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(path, original + "sp,0,100,0,5,6,site01\n").unwrap();
    let p: Project = serde_json::from_value(cfg).unwrap();
    let reason = execute(&p, &tmp.path().join("bad"))
        .unwrap_err()
        .to_string();
    assert!(reason.contains("SDMFLOW_TUNING_SITE_CONFLICT"), "{reason}");
}

#[test]
fn grouped_fit_cannot_use_a_second_ungrouped_tree_validation() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, field, cv) in [
        ("CTA", "cta_xval", "group"),
        ("GBM", "gbm_cv_folds", "grid"),
    ] {
        let mut cfg = spatial_formula(tmp.path(), cv, 12, &[]);
        cfg["models"] = json!([name]);
        cfg["search"] = json!({});
        cfg["tree"] = json!({"trees":3});
        cfg["tree"][field] = json!(3);
        let p: Project = serde_json::from_value(cfg.clone()).unwrap();
        let out = tmp.path().join(name);
        let reason = execute(&p, &out).unwrap_err().to_string();
        assert!(
            reason.contains("SDMFLOW_TUNING_UNGROUPED_CV") && reason.contains(field),
            "{reason}"
        );
        assert!(!out.exists());
        cfg["tree"][field] = json!(0);
        let valid = run(cfg, tmp.path(), name);
        assert_eq!(valid[name]["tuning"][0]["inner_strategy"], cv);
    }
}

#[test]
fn impossible_and_inert_design_axes_are_rejected_before_fitting() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = sample(tmp.path(), false);
    cfg["search"]["GLM"]["axes"]["interactions"] = json!([1, 2]);
    let project: Project = serde_json::from_value(cfg).unwrap();
    let reason = execute(&project, &tmp.path().join("interactions"))
        .unwrap_err()
        .to_string();
    assert!(
        reason.contains("SDMFLOW_TUNING_AXIS") && reason.contains("interactions"),
        "{reason}"
    );
    let mut cfg = sample(tmp.path(), false);
    cfg["categorical"] = json!(["var_t", "var_r"]);
    let project: Project = serde_json::from_value(cfg).unwrap();
    let reason = execute(&project, &tmp.path().join("formula"))
        .unwrap_err()
        .to_string();
    assert!(
        reason.contains("SDMFLOW_TUNING_AXIS") && reason.contains("formula"),
        "{reason}"
    );
}

#[test]
fn all_native_axes_reproduce_their_direct_manual_fit_across_outer_folds() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut cfg = sample(dir, false);
    let settings = json!({
        "GLM":{"ridge":0.2,"formula":"polynomial","interactions":1},
        "SRE":{"sre_quantile":0.05},
        "CTA":{"cta_depth":4,"cta_min_split":6,"cta_min_leaf":2,"cta_cp":0.02},
        "RF":{"trees":5,"depth":3,"mtry":1,"min_leaf":2},
        "RFd":{"trees":5,"depth":3,"mtry":1,"min_leaf":2},
        "GBM":{"trees":5,"gbm_depth":2,"gbm_min_leaf":2,"gbm_shrinkage":0.05,"gbm_subsample":0.8},
        "XGBOOST":{"trees":5,"depth":3,"mtry":1,"min_leaf":2,"lambda":0.5,"gamma":0.2,"subsample":0.9,"shrinkage":0.2},
        "ANN":{"ann_units":4,"batch":9,"learning_rate":0.02,"epochs":3,"decay":0.001},
        "DNN":{"dnn_layers":[4,2],"batch":9,"learning_rate":0.02,"epochs":3,"decay":0.001},
        "GAM":{"smoothing":0.25},"MARS":{"mars_penalty":0.5},
        "FDA":{"fda_penalty":0.5},"MAXNET":{"maxnet_penalty":2.0}
    });
    let names = settings
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    cfg["models"] = json!(names);
    cfg["tree"] = json!({"cta_xval":0});
    let mut manual = cfg.clone();
    manual["tune"] = json!(false);
    manual["search"] = json!({});
    manual["parameters"] = json!({});
    for name in &names {
        let mut axes = json!({});
        for (key, value) in settings[name].as_object().unwrap() {
            axes[key] = json!([value]);
            match name.as_str() {
                "GLM" | "SRE" => manual[key] = value.clone(),
                "CTA" | "RF" | "RFd" | "GBM" | "XGBOOST" => manual["tree"][key] = value.clone(),
                _ => manual["parameters"][key] = value.clone(),
            }
        }
        cfg["search"][name] = json!({"axes":axes,"folds":2,"budget":1});
    }
    let metrics = run(cfg, dir, "search");
    let control = run(manual, dir, "manual");
    for name in &names {
        for record in metrics[name]["tuning"].as_array().unwrap() {
            assert_eq!(record["chosen"], settings[name], "{name}");
        }
        assert_eq!(
            metrics[name]["out_of_fold"], control[name]["out_of_fold"],
            "{name}"
        );
    }
    let load = |folder: &str| {
        csv::Reader::from_path(dir.join(folder).join("samples.csv"))
            .unwrap()
            .records()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    assert_eq!(load("search"), load("manual"));
}
