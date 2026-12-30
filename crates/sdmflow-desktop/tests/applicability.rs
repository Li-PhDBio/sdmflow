use sdmflow_desktop::{
    example,
    project::{self, Progress, Project},
};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use tiff::decoder::{Decoder, DecodingResult};

fn json_file(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn raster(path: &Path) -> Vec<f32> {
    let mut decoder = Decoder::new(fs::File::open(path).unwrap()).unwrap();
    let DecodingResult::F32(layer) = decoder.read_image().unwrap() else {
        panic!("expected f32")
    };
    layer
}

#[test]
fn cold_fir_aoa_follows_the_real_grid_mask_and_reordered_scenarios() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("sample");
    let out = tmp.path().join("analysis");
    example::export(&source).unwrap();
    let mut p = Project::load(&source.join("project.json")).unwrap();
    p.aoa = true;
    p.models = vec!["GLM".into()];
    p.importance_reps = 0;
    p.scenarios
        .insert("reversed".into(), p.layers.iter().cloned().rev().collect());
    project::execute(&p, &out).unwrap();
    let metadata = json_file(&out.join("aoa.json"));
    let threshold = metadata["threshold"].as_f64().unwrap();
    assert_eq!(metadata["n_train"], 1234);
    assert_eq!(metadata["n_validation"], 1234);
    assert_eq!(metadata["method"], "L2");
    assert_eq!(metadata["variables"], json!(["bio01", "bio07", "bio12"]));
    let mut reference = Vec::new();
    for name in ["current", "reversed"] {
        let folder = out.join(name);
        let layers = json_file(&folder.join("layers.json"));
        let listing = layers["outputs"].as_array().unwrap();
        assert!(listing.contains(&json!("DI")) && listing.contains(&json!("AOA")));
        let base = raster(&folder.join("probability.tif"));
        let distances = raster(&folder.join("DI.tif"));
        let support = raster(&folder.join("AOA.tif"));
        assert_eq!(base.len(), 150 * 120);
        assert_eq!(distances.len(), base.len());
        assert_eq!(support.len(), base.len());
        let mut inside = 0;
        let mut valid = 0;
        for i in 0..base.len() {
            if base[i] == -9999. {
                assert_eq!((distances[i], support[i]), (-9999., -9999.));
                continue;
            }
            assert!(distances[i].is_finite() && distances[i] >= 0.);
            assert!(support[i] == 0. || support[i] == 1.);
            if (distances[i] as f64 - threshold).abs() > 1e-6 {
                assert_eq!(support[i] == 1., (distances[i] as f64) <= threshold);
            }
            inside += usize::from(support[i] == 1.);
            valid += 1usize;
        }
        assert_eq!(valid, 5176);
        assert_eq!(metadata["scenarios"][name]["valid"], valid);
        assert_eq!(metadata["scenarios"][name]["inside"], inside);
        if !reference.is_empty() {
            assert_eq!(reference, distances);
        }
        reference = distances;
    }
    assert!(project::restore(&out).unwrap().is_some());
    let err = project::project_batch(
        &out,
        &p,
        &tmp.path().join("unsupported"),
        &Progress::default(),
    )
    .unwrap_err();
    assert!(err.to_string().contains("SDMFLOW_AOA_ARCHIVE"));
}

fn inputs(root: &Path) -> Project {
    let source = root.join("rows.csv");
    let mut text = String::from("species,response,fold,u,w\n");
    for i in 0..100 {
        let u = -1. + 2. * i as f64 / 99.;
        let w = u + 0.03 * ((i + 1) as f64).cos();
        text.push_str(&format!("Example,{},{},{u},{w}\n", i % 2, 1 + i % 5));
    }
    fs::write(&source, text).unwrap();
    let test = root.join("points.csv");
    fs::write(&test, "w,u\n0,0\n-0.8,0.8\n1.2,1.2\n0.35,0.35\n").unwrap();
    serde_json::from_value(json!({
        "observations":source,"table_columns":["u","w"],"models":["GLM"],
        "response":"binary","cv":"user","weights":"uniform","aoa":true,
        "importance_reps":0,"scenarios":{"test":[test]},"binary_metrics":["TSS"]
    }))
    .unwrap()
}

#[test]
fn csv_aoa_reproduces_cast_without_changing_prediction_columns_or_retraining() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = inputs(tmp.path());
    let baseline = tmp.path().join("off");
    p.aoa = false;
    project::execute(&p, &baseline).unwrap();
    assert!(!baseline.join("aoa.json").exists());
    let out = tmp.path().join("on");
    p.aoa = true;
    project::execute(&p, &out).unwrap();
    let m = json_file(&out.join("aoa.json"));
    assert!((m["threshold"].as_f64().unwrap() - 0.05158088177244911).abs() < 1e-9);
    let audit = json_file(&out.join("audit.json"));
    assert_eq!(audit["reused_folds"], 5);
    assert_eq!(audit["reused_full"], 1);
    let mut old = csv::Reader::from_path(baseline.join("test/predictions.csv")).unwrap();
    let mut new = csv::Reader::from_path(out.join("test/predictions.csv")).unwrap();
    let oldn = old.headers().unwrap().len();
    assert_eq!(new.headers().unwrap().get(oldn), Some("DI"));
    assert_eq!(new.headers().unwrap().get(oldn + 1), Some("AOA"));
    let estimated = new.records().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(estimated.len(), 4);
    let expected = [0.0222044841, 1.1560978348, 0.2754587722, 0.0177618822];
    for (i, record) in old.records().enumerate() {
        let record = record.unwrap();
        assert_eq!(
            record.iter().collect::<Vec<_>>(),
            estimated[i].iter().take(oldn).collect::<Vec<_>>()
        );
        assert!((expected[i] - estimated[i][oldn].parse::<f64>().unwrap()).abs() < 1e-9);
        assert_eq!(&estimated[i][oldn + 1], ["1", "0", "0", "1"][i]);
    }
}

#[test]
fn categorical_aoa_is_rejected_before_partial_results_are_written() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = inputs(tmp.path());
    p.categorical = vec!["u".into()];
    let out = tmp.path().join("no");
    let err = project::execute(&p, &out).unwrap_err();
    assert!(err.to_string().contains("SDMFLOW_AOA_CATEGORICAL"));
    assert!(!out.exists());
}
