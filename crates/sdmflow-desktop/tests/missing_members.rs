//! Incomplete member stacks: deliberately distinguish the historical R sum
//! from a probability renormalized over the eligible contributors.
use sdmflow_desktop::project::{self, Progress, Project};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use tiff::{
    decoder::{Decoder, DecodingResult},
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};
const NA: f32 = -9999.;
type Row = BTreeMap<String, String>;
fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn rows(path: impl AsRef<Path>) -> Vec<Row> {
    csv::Reader::from_path(path)
        .unwrap()
        .deserialize()
        .map(Result::unwrap)
        .collect()
}
fn num(row: &Row, k: &str) -> f64 {
    row[k].parse().unwrap()
}
fn close(x: f64, t: f64) {
    assert!((x - t).abs() < 1e-6, "{x} vs {t}")
}
fn train(root: &Path, method: &str) -> PathBuf {
    let csv = root.join("sample.csv");
    let mut data = "species,response,fold,a,b\n".to_string();
    let factor = matches!(method, "EMmode" | "EMfreq");
    for i in 0..150 {
        let y = if factor { i / 50 } else { usize::from(i >= 75) };
        data.push_str(&format!("sp,{y},{},{i},{}\n", 1 + i % 3, (i * 13) % 29));
    }
    fs::write(&csv, data).unwrap();
    let models = if factor {
        json!(["CTA", "RF", "MARS"])
    } else {
        json!(["GLM", "CTA", "SRE"])
    };
    let mut cfg = json!({"observations":csv,"table_columns":["a","b"],"models":models,"response":if factor{"ordinal"}else{"binary"},
 "weights":"uniform","cv":"user","importance_reps":0,"workers":2,"em_by":"all","member_source":"full","ensemble":method,
 "selection_metric":"user","user_scores":{"PA1_allRun_GLM":1.,"PA1_allRun_CTA":3.,"PA1_allRun_SRE":0.}});
    if factor {
        cfg["user_scores"] = json!({"PA1_allRun_CTA":1.,"PA1_allRun_RF":1.,"PA1_allRun_MARS":1.});
    }
    let p = serde_json::from_value(cfg).unwrap();
    let out = root.join("learned");
    project::execute(&p, &out).unwrap();
    out.join("ensembles/all")
}
fn plan(file: PathBuf) -> Project {
    let mut p = Project {
        ensemble_na_rm: true,
        ..Project::default()
    };
    p.prediction_stacks.insert("current".into(), vec![file]);
    p
}
fn table(root: &Path) -> PathBuf {
    let file = root.join("values.csv");
    fs::write(&file,"PA1_allRun_GLM,PA1_allRun_CTA,PA1_allRun_SRE\n0.2,0.6,0.9\n0.2,NA,0.9\n,0.6,0.8\nNA,NaN,0.4\nNA,,NA\n0.9,0.1,NA\n").unwrap();
    file
}
fn run(models: &Path, p: &Project, dir: &Path) -> PathBuf {
    project::project_batch(models, p, dir, &Progress::default()).unwrap();
    dir.join("jobs/J001/current")
}
#[test]
fn missing_scores_need_explicit_permission_and_malformed_cells_are_never_missing() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let models = train(root, "EMwmean");
    let file = table(root);
    let mut p = plan(file.clone());
    p.ensemble_na_rm = false;
    assert!(
        project::project_batch(&models, &p, &root.join("strict"), &Progress::default()).is_err()
    );
    assert!(!root.join("strict").exists());
    p.ensemble_na_rm = true;
    for token in ["bad", "Inf", "-0.1", "1.1"] {
        fs::write(
            &file,
            format!("PA1_allRun_GLM,PA1_allRun_CTA,PA1_allRun_SRE\n{token},NA,0.4\n"),
        )
        .unwrap();
        let err = project::project_batch(&models, &p, &root.join("invalid"), &Progress::default())
            .unwrap_err()
            .to_string();
        assert!(err.contains("SDMFLOW_INVALID_PREDICTION"), "{err}");
        assert!(!root.join("invalid").exists());
    }
}
#[test]
fn table_redoes_only_the_weight_denominator_and_never_fills_absent_probabilities() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let models = train(root, "EMwmean");
    let mut p = plan(table(root));
    p.binary_metrics = vec!["TSS".into()];
    p.filter_metrics = vec!["TSS".into()];
    let dest = run(&models, &p, &root.join("table"));
    let result = rows(dest.join("predictions.csv"));
    assert_eq!(result.len(), 6);
    for (i, (n, w, raw, val)) in [
        (3, 1., 0.5, Some(0.5)),
        (2, 0.25, 0.05, Some(0.2)),
        (2, 0.75, 0.45, Some(0.6)),
        (1, 0., 0., None),
        (0, 0., 0., None),
        (2, 1., 0.3, Some(0.3)),
    ]
    .into_iter()
    .enumerate()
    {
        let r = &result[i];
        close(num(r, "available_members"), n as f64);
        close(num(r, "available_weight"), w);
        close(num(r, "reference_na_weighted"), raw);
        if let Some(v) = val {
            close(num(r, "ensemble"), v);
        } else {
            for key in ["ensemble", "binary", "filtered"] {
                assert!(r[key].is_empty(), "{key}");
            }
        }
    }
    assert!(result[1]["PA1_allRun_CTA"].is_empty());
    assert!(result[1]
        .iter()
        .filter(|(k, _)| k.starts_with("PA1_allRun_CTA_"))
        .all(|(_, v)| v.is_empty()));
    assert!(result[4]
        .iter()
        .filter(|(k, _)| k.starts_with("ensemble_"))
        .all(|(_, v)| v.is_empty()));
    let comp = rows(dest.join("ensemble_outputs.csv"));
    assert_eq!(comp.len(), 6);
    assert_eq!(comp[4]["n_members"], "0");
    assert!(comp[4]["prediction"].is_empty());
    assert!(comp[3]["EMwmean"].is_empty());
    close(num(&comp[3], "EMmean"), 0.4);
}
fn tif(path: &Path, v: &[f32]) {
    let mut enc = TiffEncoder::new(fs::File::create(path).unwrap()).unwrap();
    let mut img = enc.new_image::<Gray32Float>(v.len() as u32, 1).unwrap();
    let m = img.encoder();
    m.write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
        .unwrap();
    m.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 100., 10., 0.][..])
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
}
fn pixels(dir: &Path, key: &str) -> Vec<f32> {
    let mut d = Decoder::new(fs::File::open(dir.join(format!("{key}.tif"))).unwrap()).unwrap();
    match d.read_image().unwrap() {
        DecodingResult::F32(v) => v,
        _ => panic!("expected float"),
    }
}
#[test]
fn raster_retains_individual_masks_and_keeps_weighted_reference_missing() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let models = train(root, "EMwmean");
    let mut stack = vec![];
    for (name, v) in [
        ("GLM", [0.2, 0.2, NA, NA, NA, 0.9]),
        ("CTA", [0.6, NA, 0.6, NA, NA, 0.1]),
        ("SRE", [0.9, 0.9, 0.8, 0.4, NA, NA]),
    ] {
        let path = root.join(format!("PA1_allRun_{name}.tif"));
        tif(&path, &v);
        stack.push(path);
    }
    let mut p = Project::default();
    p.prediction_stacks.insert("current".into(), stack);
    let strict = run(&models, &p, &root.join("strict"));
    assert_eq!(
        pixels(&strict, "probability")
            .iter()
            .filter(|v| **v != NA)
            .count(),
        2
    );
    p.ensemble_na_rm = true;
    let d = run(&models, &p, &root.join("new"));
    assert_eq!(
        pixels(&d, "available_members"),
        vec![3., 2., 2., 1., 0., 2.]
    );
    assert_eq!(
        pixels(&d, "available_weight"),
        vec![1., 0.25, 0.75, 0., 0., 1.]
    );
    assert_eq!(
        pixels(&d, "PA1_allRun_GLM"),
        vec![0.2, 0.2, NA, NA, NA, 0.9]
    );
    for (a, b) in pixels(&d, "probability")
        .into_iter()
        .zip([0.5, 0.2, 0.6, -9999., -9999., 0.3])
    {
        close(f64::from(a), b);
    }
    assert_eq!(
        pixels(&d, "reference_na_weighted"),
        vec![0.5, NA, NA, NA, NA, NA]
    );
    assert_eq!(read(d.join("layers.json"))["valid_pixels"], 4);
    assert_eq!(pixels(&d, "EMcv")[3], NA);
}
#[test]
fn committee_uses_valid_thresholds_and_ignores_empty_rows() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let models = train(root, "EMca");
    let d = run(&models, &plan(table(root)), &root.join("pred"));
    let v = rows(d.join("predictions.csv"));
    for (i, target) in [(0, 2. / 3.), (1, 0.5), (2, 1.), (3, 0.), (5, 0.5)] {
        close(num(&v[i], "ensemble"), target);
    }
    assert!(v[4]["ensemble"].is_empty());
}
#[test]
fn categorical_frequency_exposes_original_and_available_denominators() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let models = train(root, "EMfreq");
    let f = root.join("classes.csv");
    fs::write(
        &f,
        "PA1_allRun_CTA,PA1_allRun_RF,PA1_allRun_MARS\n2,2,NA\n0,NA,1\nNA,NA,NA\n0,1,2\n",
    )
    .unwrap();
    let d = run(&models, &plan(f), &root.join("pred"));
    let v = rows(d.join("predictions.csv"));
    close(num(&v[0], "frequency"), 1.);
    close(num(&v[0], "reference_na_frequency"), 2. / 3.);
    close(num(&v[1], "ensemble"), 0.);
    close(num(&v[1], "frequency"), 0.5);
    close(num(&v[1], "reference_na_frequency"), 1. / 3.);
    assert!(v[2]["ensemble"].is_empty() && v[2]["frequency"].is_empty());
}

#[test]
fn probability_intervals_use_available_sd_with_the_original_reference_count() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let input = root.join("training.csv");
    let mut text = String::from("species,response,fold,a,b\n");
    for i in 0..150 {
        text.push_str(&format!(
            "sp,{},{},{i},{}\n",
            usize::from(i >= 75),
            i % 3 + 1,
            (i * 13) % 29
        ));
    }
    fs::write(&input, text).unwrap();
    let cfg = json!({"observations":input,"models":["CTA","GLM"],"table_columns":["a","b"],"response":"binary","weights":"uniform","cv":"user",
     "member_source":"folds","workers":2,"em_by":"all","importance_reps":0,
     "ensemble_rules":[{"metric":"AUCroc","threshold":0.0,"method":"EMmean","mode":"reference"}]});
    let trained = root.join("model");
    project::execute(&serde_json::from_value(cfg).unwrap(), &trained).unwrap();
    let ensemble = trained.join("ensembles/rule01_AUCroc_EMmean/all");
    let meta = read(ensemble.join("members.json"));
    let names = meta["members"].as_array().unwrap();
    let mut paths = Vec::new();
    for (j, name) in names.iter().enumerate() {
        let f = root.join(format!("{}.tif", name.as_str().unwrap()));
        let x = match j {
            0 => 0.4,
            1 => 0.6,
            _ => NA,
        };
        tif(&f, &[x, if j == 0 { 0.45 } else { NA }, NA, 0.5]);
        paths.push(f);
    }
    let mut p = Project {
        ensemble_na_rm: true,
        ..Project::default()
    };
    p.prediction_stacks.insert("current".into(), paths);
    let out = run(&ensemble, &p, &root.join("new"));
    let low = pixels(&out, "EMciInf_probability");
    let high = pixels(&out, "EMciSup_probability");
    let sd = (0.02f64).sqrt();
    let delta = sd
        * sdmflow_engine::ensemble::biomod_critical(names.len(), 0.05)
            .unwrap()
            .unwrap();
    close(f64::from(low[0]), 0.5 - delta);
    close(f64::from(high[0]), 0.5 + delta);
    assert_eq!(low[1..], [NA, NA, 0.5]);
    // terra rounds a tie at 0.5 upwards, in contrast to the data.frame path.
    assert_eq!(pixels(&out, "EMciInf")[3], 1.);
    assert_eq!(pixels(&out, "EMciSup")[3], 1.);
    let d = sd
        * sdmflow_engine::ensemble::critical(2, 0.05)
            .unwrap()
            .unwrap();
    close(f64::from(pixels(&out, "lower")[0]), 0.5 - d);
    assert_eq!(
        pixels(&out, "available_members"),
        vec![2., 1., 0., names.len() as f32]
    );
}

#[test]
fn decay_below_one_favors_lower_ranks_without_losing_the_original_order() {
    use sdmflow_engine::selection::{normalized_weights, reference_weights};
    let a = [0.94, 0.944, 0.953, 0.948, 0.939];
    let r = reference_weights(&a, &[true; 5], Some(0.5)).unwrap();
    assert_eq!(r, [0.258, 0.129, 0.032, 0.064, 0.517]);
    for d in [0.5, 0.01, 1e-5, 1e-120, f64::MIN_POSITIVE] {
        let w = normalized_weights(&a, &[true; 5], Some(d)).unwrap();
        assert!(w.iter().all(|v| v.is_finite() && *v >= 0.));
        close(w.iter().sum(), 1.);
        assert!(w[4] > w[2]);
    }
    let t = normalized_weights(&[0.9, 0.9, 0.3, 0.], &[true; 4], Some(0.5)).unwrap();
    close(t[0], 1.5 / 7.);
    close(t[1], 1.5 / 7.);
    close(t[2], 4. / 7.);
    close(t[3], 0.);
    assert!(reference_weights(&a, &[true; 5], Some(1e-5))
        .unwrap()
        .is_empty());
    for d in [0., -1., f64::INFINITY, f64::NAN] {
        assert!(normalized_weights(&a, &[true; 5], Some(d)).is_err());
        assert!(reference_weights(&a, &[true; 5], Some(d)).is_err());
    }
}
#[test]
fn reverse_rank_coefficients_are_saved_and_forecast_without_refitting() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("input.csv");
    let mut data = String::from("species,response,a,fold\n");
    for i in 0..90 {
        data.push_str(&format!("sp,{},{i},{}\n", usize::from(i >= 45), i % 3 + 1));
    }
    fs::write(&path, data).unwrap();
    let p=serde_json::from_value(json!({"observations":path,"table_columns":["a"],"models":["CTA"],"response":"binary","cv":"user","weights":"uniform","importance_reps":0,"member_source":"folds","em_by":"all","selection_metric":"user","ensemble":"EMwmean","weight_decay":0.5,"user_scores":{"PA1_RUN1_CTA":0.8,"PA1_RUN2_CTA":0.5,"PA1_RUN3_CTA":0.1}})).unwrap();
    let out = root.join("trained");
    project::execute(&p, &out).unwrap();
    let g = out.join("ensembles/all");
    let doc = read(g.join("members.json"));
    assert_eq!(doc["weight_decay_direction"], "lower_rank_first");
    for (i, target) in [1. / 7., 2. / 7., 4. / 7.].into_iter().enumerate() {
        close(doc["weights"][i].as_f64().unwrap(), target);
    }
    let replay = root.join("replay");
    project::forecast(&g, &[path], &replay, &Progress::default()).unwrap();
    assert_eq!(
        rows(g.join("current/predictions.csv")),
        rows(replay.join("current/predictions.csv"))
    );
}
