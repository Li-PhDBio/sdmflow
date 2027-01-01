//! Independent reference cases for ensemble selection, OOF pooling and range changes.
use sdmflow_desktop::project::{self, Progress, Project};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};
use tiff::{
    decoder::{Decoder, DecodingResult},
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};

fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
type Row = BTreeMap<String, String>;
fn rows(path: impl AsRef<Path>) -> Vec<Row> {
    csv::Reader::from_path(path)
        .unwrap()
        .deserialize()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}
fn number(r: &Row, key: &str) -> f64 {
    r[key].parse().unwrap()
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() < 1e-9, "{x} != {y}");
}

fn fixture(root: &Path) -> Value {
    let path = root.join("input.csv");
    let mut data = String::from("species,response,fold1,fold2,a,b\n");
    for i in 0..90 {
        let label = usize::from((i * 11 + 5) % 23 < 3 + i / 6);
        data.push_str(&format!(
            "sp,{label},{},{},{i},{}\n",
            1 + i % 3,
            1 + (i / 3) % 3,
            (7 * i + 2) % 17
        ));
    }
    fs::write(&path, data).unwrap();
    json!({"observations":path,"table_columns":["a","b"],"models":["GLM","CTA"],"response":"binary","cv":"user","weights":"uniform","workers":2,
        "cv_repetitions":2,"importance_reps":0,"member_source":"both","em_by":"all","ensemble":"EMmean",
        "group_diagnostics":{"pooled_oof":true,"importance_reps":2,"curve_points":0,"variables":["a"]}})
}
fn fit(config: &Value, out: &Path) {
    let p: Project = serde_json::from_value(config.clone()).unwrap();
    project::execute(&p, out).unwrap();
}
#[test]
fn upstream_decay_ties_only_positive_scores_and_preserves_normalized_policy() {
    use sdmflow_engine::selection::{normalized_weights, reference_weights};
    let weights =
        |scores: [f64; 4], ratio| reference_weights(&scores, &[true; 4], Some(ratio)).unwrap();
    assert_eq!(weights([0.8, 0.8, 0.7, 0.], 2.), [0.429, 0.429, 0.143, 0.]);
    assert_eq!(
        weights([0.8001, 0.8002, 0.7001, 0.], 2.),
        [0.429, 0.429, 0.143, 0.]
    );
    assert_eq!(
        weights([0.95, 0.81, 0.8104, 0.6], 1.1234),
        [0.295, 0.248, 0.248, 0.208]
    );
    assert_eq!(
        weights([0.833, 0.777, 0.777, 0.4], 1.6),
        [0.443, 0.225, 0.225, 0.108]
    );
    let w = normalized_weights(&[0.8001, 0.8002, 0.7001, 0.], &[true; 4], Some(2.)).unwrap();
    assert!(w[0] < w[1]);
    close(w.iter().sum(), 1.);
    assert_eq!(w[3], 0.);
}
#[test]
fn repeated_folds_predict_each_identity_once_with_only_its_held_out_members() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let out = root.join("fit");
    fit(&fixture(root), &out);
    let g = out.join("ensembles/all");
    let meta = read(g.join("metrics.json"));
    assert_eq!(meta["validation"]["n"], 0);
    let score = &meta["pooled_oof"];
    assert_eq!(score["status"], "complete");
    assert_eq!(score["n"], 90);
    assert_eq!(score["cohorts"], 9);
    assert_eq!(score["eligible_members"], 12);
    assert_eq!(score["validation_used_for_selection"], true);
    assert!(score["raw"]["AUCroc"].is_number());
    let roster = rows(g.join("pooled_oof_members.csv"));
    assert!(roster.iter().all(|r| !r["member"].contains("allRun")));
    let pred = rows(g.join("pooled_oof.csv"));
    assert_eq!(pred.len(), 90);
    let orig: Vec<_> = (1..=2)
        .map(|k| rows(out.join(format!("PA1_RUN{k}/samples.csv"))))
        .collect();
    for r in &pred {
        let mut y = 0.;
        assert_eq!(&r["n_members"], "4");
        let active = roster
            .iter()
            .filter(|m| m["cohort"] == r["cohort"])
            .collect::<Vec<_>>();
        assert_eq!(active.len(), 4);
        for (k, table) in orig.iter().enumerate() {
            let x = table
                .iter()
                .find(|v| v["source_row"] == r["source_row"])
                .unwrap();
            for name in ["GLM", "CTA"] {
                let member = format!("PA1_CV{}_RUN{}_{name}", k + 1, x["fold"]);
                assert!(active.iter().any(|m| m["member"] == member));
                y += number(x, &format!("oof_{name}"));
            }
        }
        close(number(r, "prediction"), y / 4.);
    }
    let importance = rows(g.join("pooled_oof_importance.csv"));
    assert_eq!(importance.len(), 2);
    assert!(importance
        .iter()
        .all(|r| r["variable"] == "a" && r["status"] == "ok"));
    assert!(rows(out.join("ensembles/scores.csv"))
        .iter()
        .any(|r| r["partition"] == "pooled_oof" && r["metric"] == "AUCroc"));
    assert!(project::restore(&out).unwrap().is_some());
    fs::write(g.join("pooled_oof.csv"), "tampered").unwrap();
    assert!(project::restore(&out).is_err());
}
#[test]
fn zero_weight_and_full_models_cannot_enter_oof_even_when_no_prediction_is_possible() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    cfg["models"] = json!(["CTA"]);
    cfg["ensemble"] = json!("EMwmean");
    cfg["cv_repetitions"] = json!(1);
    cfg["selection_metric"] = json!("user");
    cfg["user_scores"] =
        json!({"PA1_RUN1_CTA":0.6,"PA1_RUN2_CTA":0.0,"PA1_RUN3_CTA":0.0,"PA1_allRun_CTA":1.0});
    cfg["group_diagnostics"] = json!({"pooled_oof":true,"importance_reps":0,"curve_points":0});
    let dst = root.join("out");
    fit(&cfg, &dst);
    let group = dst.join("ensembles/all");
    let s = read(group.join("metrics.json"));
    assert_eq!(s["pooled_oof"]["n"], 30);
    close(s["pooled_oof"]["coverage"].as_f64().unwrap(), 1. / 3.);
    let table = rows(group.join("pooled_oof_members.csv"));
    assert_eq!(table.len(), 1);
    assert_eq!(table[0]["member"], "PA1_RUN1_CTA");
    close(number(&table[0], "coefficient"), 1.);
    assert!(!group.join("pooled_oof_importance.csv").exists());
    cfg["member_source"] = json!("full");
    cfg["user_scores"] = json!({"PA1_allRun_CTA":1.0});
    let dst = root.join("full");
    fit(&cfg, &dst);
    let g = dst.join("ensembles/all");
    assert_eq!(
        read(g.join("metrics.json"))["pooled_oof"]["reason"],
        "no_eligible_folds"
    );
    assert!(!g.join("pooled_oof.csv").exists());
}
#[test]
fn companion_rows_have_explicit_units_and_do_not_replace_primary_scores() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    cfg["member_source"] = json!("folds");
    cfg["cv_repetitions"] = json!(1);
    cfg["em_by"] = json!("PA+run");
    cfg.as_object_mut().unwrap().remove("group_diagnostics");
    let dst = root.join("with");
    fit(&cfg, &dst);
    let g = dst.join("ensembles/PA1_RUN1");
    let original = rows(g.join("group_predictions.csv"));
    let outputs = rows(g.join("ensemble_outputs.csv"));
    assert_eq!(outputs.len(), 90);
    assert!(!g.join("pooled_oof.csv").exists());
    for (a, b) in original.iter().zip(outputs.iter()) {
        assert_eq!(a["partition"], b["partition"]);
        assert_eq!(a["source_row"], b["source_row"]);
        close(number(a, "prediction"), number(b, "EMmean"));
        close(number(b, "EMmedian"), number(b, "EMmean"));
        if !b["EMcv"].is_empty() {
            close(number(b, "EMcv"), number(b, "cv_ratio") * 100.);
        }
        assert!(number(b, "EMciInf") >= 0. && number(b, "EMciSup") <= 1.);
        assert!(b["EMmode"].is_empty() && b["EMfreq"].is_empty());
    }
}

fn layer(root: &Path, p: &mut Project, name: &str, origin: f64, v: &[f32]) {
    let d = root.join(name);
    fs::create_dir(&d).unwrap();
    let path = d.join("CTA.tif");
    let mut enc = TiffEncoder::new(fs::File::create(&path).unwrap()).unwrap();
    let mut img = enc.new_image::<Gray32Float>(v.len() as u32, 1).unwrap();
    let m = img.encoder();
    m.write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
        .unwrap();
    m.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., origin, 20., 0.][..])
        .unwrap();
    m.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )
    .unwrap();
    m.write_tag(Tag::GdalNodata, "-9999").unwrap();
    img.write_data(v).unwrap();
    p.prediction_stacks.insert(name.into(), vec![path]);
}
fn pixels(path: &Path) -> Vec<f32> {
    let mut decoder = Decoder::new(fs::File::open(path).unwrap()).unwrap();
    match decoder.read_image().unwrap() {
        DecodingResult::F32(v) => v,
        _ => panic!("unexpected type"),
    }
}
#[test]
fn numeric_ranges_apply_joint_rescaling_and_skip_missing_values() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut cfg = fixture(root);
    cfg["cv_repetitions"] = json!(1);
    cfg["member_source"] = json!("full");
    cfg["models"] = json!(["CTA"]);
    cfg["response"] = json!("count");
    cfg.as_object_mut().unwrap().remove("group_diagnostics");
    let old = root.join("model");
    fit(&cfg, &old);
    let mut p = Project {
        response: "count".into(),
        ..Project::default()
    };
    let nd = -9999.;
    layer(root, &mut p, "a", 10., &[0., 1., 2., 4., nd, 0., 8., 2.]);
    layer(root, &mut p, "b", 10., &[0., 2., 1., 4., 4., 3., 4., nd]);
    layer(root, &mut p, "flat", 10., &[4.; 8]);
    layer(root, &mut p, "same", 10., &[4.; 8]);
    layer(root, &mut p, "zero", 10., &[0.; 8]);
    layer(root, &mut p, "left", 10., &[1., 2., 3., 4., nd, nd, nd, nd]);
    layer(
        root,
        &mut p,
        "right",
        10.,
        &[nd, nd, nd, nd, 1., 2., 3., 4.],
    );
    layer(root, &mut p, "shift", 10.5, &[1.; 8]);
    p.range_pairs = [
        ("a", "b"),
        ("flat", "same"),
        ("zero", "b"),
        ("left", "right"),
        ("a", "shift"),
    ]
    .map(|(x, y)| [x.into(), y.into()])
    .to_vec();
    let out = root.join("mapped");
    project::project_batch(&old, &p, &out, &Progress::default()).unwrap();
    let v = read(out.join("projection/index.json"));
    let get = |a: &str, b: &str| {
        v["ranges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["from"] == a && r["to"] == b)
            .unwrap()
            .clone()
    };
    let pair = get("a", "b");
    assert_eq!(pair["basis"], "numeric_change");
    assert_eq!(pair["common_cells"], 6);
    assert_eq!(pair["Loss"], 2.);
    assert_eq!(pair["Gain"], 2.);
    assert_eq!(pair["Stable_Abs"], 1.);
    assert_eq!(pair["Stable_Pres"], 1.);
    assert_eq!(pair["biomod2"]["PercLoss"], 66.667);
    let dir = out
        .join("projection")
        .join(pair["folder"].as_str().unwrap());
    assert_eq!(
        pixels(&dir.join("change.tif")),
        vec![0., 1., -2., -1., nd, 1., -2., nd]
    );
    assert_eq!(
        pixels(&dir.join("difference.tif")),
        vec![0., 0.125, -0.125, 0., nd, 0.375, -0.5, nd]
    );
    let flat = get("flat", "same");
    assert_eq!(
        pixels(
            &out.join("projection")
                .join(flat["folder"].as_str().unwrap())
                .join("difference.tif")
        ),
        vec![0.; 8]
    );
    assert_eq!(get("zero", "b")["percentage_status"], "zero_baseline");
    assert_eq!(get("left", "right")["status"], "no_common_cells");
    assert_eq!(get("a", "shift")["status"], "different_grid");
}

#[test]
fn disjoint_background_sets_pool_only_actual_out_of_fold_predictions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = root.join("input.csv");
    let mut data = "species,response,a,b\n".to_owned();
    for i in 0..140 {
        data.push_str(&format!(
            "sp,{},{},{}\n",
            if i < 40 { "1" } else { "NA" },
            i % 19,
            i * 37 % 89
        ));
    }
    fs::write(&file, data).unwrap();
    let cfg = json!({"observations":file,"response":"presence","seed":37,
        "models":["GLM","SRE"],"models_pa":{"GLM":[1,2],"SRE":[2]},"pa_repetitions":2,
        "em_by":"all","ensemble":"EMmean","member_source":"folds","background":40,
        "folds":3,"table_columns":["a","b"],"importance_reps":0,"workers":2,
        "group_diagnostics":{"pooled_oof":true,"importance_reps":1,"curve_points":0}});
    let out = root.join("pa");
    fit(&cfg, &out);
    let group = out.join("ensembles/all");
    let mut expected = BTreeMap::<String, Vec<f64>>::new();
    for pa in 1..=2 {
        for row in rows(out.join(format!("PA{pa}_RUN1/samples.csv"))) {
            let scores = expected.entry(row["source_row"].clone()).or_default();
            scores.push(number(&row, "oof_GLM"));
            if pa == 2 {
                scores.push(number(&row, "oof_SRE"));
            }
        }
    }
    let predictions = rows(group.join("pooled_oof.csv"));
    assert_eq!(predictions.len(), expected.len());
    assert!(expected.len() > 80);
    for row in predictions {
        let values = expected.remove(&row["source_row"]).unwrap();
        assert_eq!(values.len().to_string(), row["n_members"]);
        close(
            number(&row, "prediction"),
            values.iter().sum::<f64>() / values.len() as f64,
        );
    }
    assert!(expected.is_empty());
    let p: Project = serde_json::from_value(cfg).unwrap();
    let replay = root.join("rerun");
    project::reassemble(&out, &p, &[file], &replay, &Progress::default()).unwrap();
    for name in [
        "pooled_oof.csv",
        "pooled_oof_members.csv",
        "pooled_oof_importance.csv",
    ] {
        assert_eq!(
            fs::read(group.join(name)).unwrap(),
            fs::read(replay.join("ensembles/all").join(name)).unwrap()
        );
    }
}
#[test]
fn validation_not_suppressed_by_na_in_another_folds_buffer() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    let mut csv = String::from("species,response,fold,lon,lat,a,b\n");
    for i in 0..60 {
        let site = i / 2;
        let lon = match site {
            0 => 179.9994,
            1 => -179.9994,
            _ => site as f64,
        } + (i % 2) as f64 * 0.00001;
        csv.push_str(&format!(
            "sp,{},{},{lon},0,{},{}\n",
            i % 2,
            site % 3 + 1,
            (i * 7) % 19,
            (i * 13) % 23
        ));
    }
    fs::write(root.join("input.csv"), csv).unwrap();
    cfg["cv_repetitions"] = json!(1);
    cfg["cv_buffer_km"] = json!(0.25);
    cfg["models"] = json!(["GLM"]);
    cfg["member_source"] = json!("folds");
    let out = root.join("run");
    fit(&cfg, &out);
    let table = rows(out.join("ensembles/all/pooled_oof.csv"));
    assert_eq!(table.len(), 60);
    assert!(table.iter().all(|r| r["n_members"] == "1"));
    let original = rows(out.join("samples.csv"));
    for r in &table {
        let raw = original
            .iter()
            .find(|v| v["source_row"] == r["source_row"])
            .unwrap();
        close(number(r, "prediction"), number(raw, "oof_GLM"));
    }
}
#[test]
fn output_for_efreq_preserves_modal_class_and_frequency() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    cfg["response"] = json!("ordinal");
    cfg["ensemble"] = json!("EMfreq");
    cfg["models"] = json!(["CTA"]);
    cfg["member_source"] = json!("folds");
    cfg["selection_metric"] = json!("Accuracy");
    let out = root.join("out");
    fit(&cfg, &out);
    let g = out.join("ensembles/all");
    let table = rows(g.join("ensemble_outputs.csv"));
    assert_eq!(table.len(), 90);
    for r in table {
        assert_eq!(r["partition"], "pooled_oof");
        assert_eq!(number(&r, "prediction"), number(&r, "EMmode"));
        assert!(matches!(number(&r, "EMfreq"), 0.5 | 1.));
        if number(&r, "EMfreq") == 0.5 {
            assert_eq!(number(&r, "EMmode"), 0.);
        }
        assert!(r["EMcv"].is_empty() && r["EMciInf"].is_empty());
    }
}
#[test]
fn held_out_cohort_reweights_only_the_matching_subset() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    cfg["cv_repetitions"] = json!(1);
    cfg["selection_metric"] = json!("user");
    cfg["ensemble"] = json!("EMwmean");
    cfg["user_scores"] = json!({"PA1_RUN1_GLM":1.,"PA1_RUN1_CTA":3.,"PA1_RUN2_GLM":1.,"PA1_RUN2_CTA":0.,"PA1_RUN3_GLM":1.,"PA1_RUN3_CTA":1.,"PA1_allRun_CTA":7.,"PA1_allRun_GLM":5.});
    let out = root.join("out");
    fit(&cfg, &out);
    let g = out.join("ensembles/all");
    let original = rows(out.join("samples.csv"));
    let mut unique = BTreeMap::new();
    for r in rows(g.join("pooled_oof.csv")) {
        let source = &r["source_row"];
        assert!(unique.insert(source.clone(), true).is_none());
        let a = original
            .iter()
            .find(|v| v["source_row"] == *source)
            .unwrap();
        let c = match a["fold"].as_str() {
            "1" => 3.,
            "2" => 0.,
            _ => 1.,
        };
        close(
            number(&r, "prediction"),
            (number(a, "oof_GLM") + c * number(a, "oof_CTA")) / (1. + c),
        );
    }
    assert_eq!(unique.len(), 90);
    let meta = read(g.join("metrics.json"));
    assert_eq!(meta["pooled_oof"]["independent_test"], false);
    assert_eq!(meta["pooled_oof"]["custom_selection"], true);
}

#[test]
fn per_scene_table_outputs_cover_all_rows_and_survive_forecast() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    cfg["member_source"] = json!("folds");
    cfg["ensemble_rules"] =
        json!([{"metric":"AUCroc","mode":"reference","method":"EMca","threshold":0.0}]);
    let path = root.join("query.csv");
    fs::write(&path, "b,a\n2,22\n4,31\n5,51\n").unwrap();
    cfg["scenarios"] = json!({"test":[path]});
    let out = root.join("fit");
    fit(&cfg, &out);
    let group = out.join("ensembles/rule01_AUCroc_EMca/all");
    let future = rows(group.join("test/ensemble_outputs.csv"));
    assert_eq!(future.len(), 3);
    let base = rows(group.join("test/predictions.csv"));
    for (r, o) in future.iter().zip(base) {
        assert!(r["response"].is_empty());
        close(number(r, "EMca"), number(r, "reference_EMca"));
        close(number(r, "prediction"), number(&o, "ensemble"));
    }
    let other = root.join("projection");
    project::forecast(&group, &[path], &other, &Progress::default()).unwrap();
    assert_eq!(rows(other.join("current/ensemble_outputs.csv")), future);
}
#[test]
fn explicit_reference_raster_exports_unrounded_probability_interval_and_preserves_nodata() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    cfg["member_source"] = json!("folds");
    cfg["cv_repetitions"] = json!(1);
    cfg["ensemble_rules"] =
        json!([{"metric":"AUCroc","mode":"reference","method":"EMmean","threshold":0.0}]);
    let out = root.join("trained");
    fit(&cfg, &out);
    let group = out.join("ensembles/rule01_AUCroc_EMmean/all");
    let mut plan = Project {
        response: "binary".into(),
        ..Project::default()
    };
    let n = read(group.join("members.json"))["members"]
        .as_array()
        .unwrap()
        .len();
    let mut stack = vec![];
    for (i, member) in read(group.join("members.json"))["members"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let alias = format!("layer{i}");
        let value = if i % 2 == 0 { 0.2 } else { 0.8 };
        layer(root, &mut plan, &alias, 10., &[value, 0., 0.5, -9999.]);
        let f = plan.prediction_stacks.remove(&alias).unwrap()[0].clone();
        let dst = f.with_file_name(format!("{}.tif", member.as_str().unwrap()));
        fs::rename(f, &dst).unwrap();
        stack.push(dst);
    }
    plan.prediction_stacks.insert("current".into(), stack);
    let dest = root.join("grid");
    project::project_batch(&group, &plan, &dest, &Progress::default()).unwrap();
    let index = read(dest.join("projection/index.json"));
    let base = if index["jobs"].is_array() {
        dest.join(index["jobs"][0]["path"].as_str().unwrap())
    } else {
        dest.clone()
    };
    let dir = base.join("current");
    let output = read(dir.join("layers.json"));
    assert!(output["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "EMciInf_probability"));
    assert!(dir.join("EMciInf.tif").exists() && dir.join("EMciSup.tif").exists());
    let low = pixels(&dir.join("EMciInf_probability.tif"));
    let high = pixels(&dir.join("EMciSup_probability.tif"));
    assert_eq!(&low[1..], &[0., 0.5, -9999.]);
    assert_eq!(&high[1..], &[0., 0.5, -9999.]);
    let x: Vec<f64> = (0..n).map(|i| if i % 2 == 0 { 0.2 } else { 0.8 }).collect();
    let mu = x.iter().sum::<f64>() / n as f64;
    let sd = (x.iter().map(|a| (a - mu).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
    let d = sd
        * sdmflow_engine::ensemble::biomod_critical(n, 0.05)
            .unwrap()
            .unwrap();
    assert!((low[0] as f64 - (mu - d).max(0.)).abs() < 1e-6);
    assert!((high[0] as f64 - (mu + d).min(1.)).abs() < 1e-6);
}

#[test]
fn reference_kappa_uses_the_fold_calibration_cut_not_the_manual_map_cutoff() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    cfg["member_source"] = json!("folds");
    cfg["cv_repetitions"] = json!(1);
    cfg["selection_dataset"] = json!("calibration");
    cfg["cutoff"] = json!(0.91);
    cfg["ensemble_rules"] =
        json!([{"metric":"KAPPA","method":"EMca","mode":"reference","threshold":0.0}]);
    cfg.as_object_mut().unwrap().remove("group_diagnostics");
    let out = root.join("trial");
    fit(&cfg, &out);
    let group = out.join("ensembles/rule01_KAPPA_EMca/all");
    let records = rows(group.join("ensemble_policy.csv"));
    let mut changed = 0;
    for r in records.iter().filter(|r| r["included"] == "true") {
        let path = out.join(format!(
            "folds/RUN{}/{}/predictions.csv",
            r["fold"], r["algorithm"]
        ));
        let cal = rows(path)
            .into_iter()
            .filter(|x| x["partition"] == "calibration");
        let (y, x): (Vec<f64>, Vec<f64>) = cal
            .map(|x| {
                (
                    number(&x, "response"),
                    (number(&x, "prediction") * 1000.).round_ties_even() / 1000.,
                )
            })
            .unzip();
        let opt = sdmflow_engine::evaluation::optimized(&y, &x, 100).unwrap();
        let t = opt["KAPPA"].cutoff.unwrap();
        close(number(r, "training_cutoff"), t);
        close(number(r, "reference_cutoff"), t);
        close(number(r, "actual_cutoff"), t);
        if (t - 0.91).abs() > 1e-5 {
            changed += 1;
        }
    }
    assert!(changed > 0);
}

#[test]
fn explicit_reference_scores_use_calibration_only_and_never_fill_empty_intersections() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut cfg = fixture(root);
    cfg["cv_repetitions"] = json!(1);
    cfg["member_source"] = json!("folds");
    cfg["em_by"] = json!("PA+run");
    cfg["ensemble_rules"] =
        json!([{"metric":"AUCroc","method":"EMmean","mode":"reference","threshold":0.0}]);
    cfg["cutoff"] = json!(0.93);
    let a = root.join("separate");
    fit(&cfg, &a);
    let group = a.join("ensembles/rule01_AUCroc_EMmean/PA1_RUN1");
    let s = rows(group.join("reference_scores.csv"));
    let cal = s
        .iter()
        .find(|r| r["partition"] == "calibration" && r["metric"] == "KAPPA")
        .unwrap();
    let val = s
        .iter()
        .find(|r| r["partition"] == "validation" && r["metric"] == "KAPPA")
        .unwrap();
    assert_eq!(cal["n"], "60");
    assert_eq!(val["n"], "30");
    assert_eq!(cal["calibration_cutoff"], val["calibration_cutoff"]);
    assert_ne!(cal["calibration_cutoff"], "0.93");
    assert!(s
        .iter()
        .filter(|r| r["metric"] == "MPA")
        .all(|r| r["score"].is_empty()));
    let obs = read(group.join("metrics.json"));
    assert_eq!(obs["reference_scores"]["status"], "complete");
    cfg["em_by"] = json!("all");
    let b = root.join("mixed");
    fit(&cfg, &b);
    let group = b.join("ensembles/rule01_AUCroc_EMmean/all");
    assert_eq!(
        read(group.join("metrics.json"))["reference_scores"]["reason"],
        "no_common_calibration"
    );
    assert!(rows(group.join("reference_scores.csv"))
        .iter()
        .all(|r| r["score"].is_empty()));
    assert_eq!(read(group.join("metrics.json"))["pooled_oof"]["n"], 90);
}

#[test]
fn biomod_policy_uses_catalog_validation_before_grouping_or_filtering() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut cfg = fixture(root);
    cfg["cv_repetitions"] = json!(1);
    cfg["em_by"] = json!("PA+run");
    cfg["selection_dataset"] = json!("biomod");
    cfg.as_object_mut().unwrap().remove("group_diagnostics");
    let out = root.join("bm");
    fit(&cfg, &out);
    let excluded = read(out.join("ensembles/PA1_allRun/members.json"));
    assert_eq!(excluded["active"], false);
    let decision = &excluded["dataset_decision"];
    assert_eq!(decision["requested"], "biomod");
    assert_eq!(decision["resolved"], "validation");
    assert_eq!(decision["catalog_members"], 8);
    assert_eq!(decision["members_with_validation"], 6);
    for m in excluded["selection"].as_array().unwrap() {
        assert_eq!(m["dataset"], "validation");
        assert_eq!(m["exclusion"], "unavailable");
    }
    let eligible = read(out.join("ensembles/PA1_RUN1/metrics.json"));
    assert_eq!(eligible["validation_used_for_selection"], true);
    assert_eq!(eligible["selection_dataset"], "validation");
    cfg["selection_dataset"] = json!("auto");
    let legacy = root.join("auto");
    fit(&cfg, &legacy);
    assert_eq!(
        read(legacy.join("ensembles/PA1_allRun/members.json"))["active"],
        true
    );
    cfg["selection_dataset"] = json!("biomod");
    cfg["chosen_members"] = json!(["PA1_allRun_GLM"]);
    let p: Project = serde_json::from_value(cfg).unwrap();
    let err = project::execute(&p, &root.join("only_full"))
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("SDMFLOW_NO_SELECTED_MEMBERS") && err.contains("biomod"),
        "{err}"
    );
    assert!(!root.join("only_full").exists());
}
#[test]
fn custom_scores_bypass_catalog_resolution_even_for_all_run_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut cfg = fixture(root);
    cfg["selection_dataset"] = json!("biomod");
    cfg["cv_repetitions"] = json!(1);
    cfg["member_source"] = json!("full");
    cfg["selection_metric"] = json!("user");
    cfg["user_scores"] = json!({"PA1_allRun_GLM":0.9,"PA1_allRun_CTA":0.8});
    cfg["ensemble"] = json!("EMwmean");
    cfg.as_object_mut().unwrap().remove("group_diagnostics");
    let out = root.join("custom");
    fit(&cfg, &out);
    let group = out.join("ensembles/all");
    let outcome = read(group.join("members.json"));
    assert_eq!(outcome["active"], true);
    assert_eq!(outcome["dataset_decision"]["resolved"], "user");
    assert_eq!(
        read(group.join("metrics.json"))["validation_used_for_selection"],
        false
    );
}
