use sdmflow_desktop::{
    example,
    project::{self, Project},
};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tiff::decoder::{Decoder, DecodingResult};

fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn raster(path: &Path) -> Vec<f32> {
    let mut reader = Decoder::new(fs::File::open(path).unwrap()).unwrap();
    let DecodingResult::F32(v) = reader.read_image().unwrap() else {
        panic!("expected Float32 raster")
    };
    v
}

fn table(root: &Path, levels: usize) -> Value {
    let rows = root.join("obs.csv");
    let mut csv = "species,response,fold,a,b,land\n".to_string();
    for i in 0..300 {
        csv.push_str(&format!(
            "sp,{},{},{},{},{}\n",
            i % 2,
            (i / 2) % 5 + 1,
            i,
            2 * i,
            (i / 10) % levels
        ));
    }
    fs::write(&rows, csv).unwrap();
    let projection = root.join("locations.csv");
    fs::write(&projection, "land,b,a\n1,80,40\n1,9999,40\n2,600,10000\n").unwrap();
    json!({"observations":rows,"table_columns":["a","b","land"],"models":["GLM"],
        "response":"binary","weights":"uniform","cv":"user","importance_reps":0,
        "categorical":["land"],"aoa":true,"seed":22,
        "aoa_options":{"density":true,"pair_sample":20_000,"encode_factors":true},
        "screen":{"max_correlation":0.95,"protect":["a"]},
        "scenarios":{"test":[projection]}})
}

#[test]
fn table_encoding_follows_screening_and_counts_neighbors_without_dropped_columns() {
    let tmp = tempfile::tempdir().unwrap();
    let p: Project = serde_json::from_value(table(tmp.path(), 3)).unwrap();
    let out = tmp.path().join("analysis");
    project::execute(&p, &out).unwrap();
    let info = read(out.join("aoa.json"));
    assert_eq!(info["source_variables"], json!(["a", "b", "land"]));
    assert_eq!(info["retained_variables"], json!(["a", "land"]));
    assert_eq!(
        info["encoded_columns"],
        json!(["a", "land[0]", "land[1]", "land[2]"])
    );
    assert_eq!(info["normalization"]["seed"], 22);
    assert_eq!(info["normalization"]["sample_size"], 20_000);
    assert_eq!(info["normalization"]["total_pairs"], 44850);
    assert!(info["normalization"]["standard_error"].as_f64().unwrap() > 0.);
    assert_eq!(info["lpd_boundary"], "inclusive");
    assert_eq!(info["lpd_reference_boundary"], "strict");
    let radius = info["lpd_radius"].as_f64().unwrap();
    let sd_numeric = (300_f64 * 301. / 12.).sqrt();
    let sd_indicator = (200_f64 / 3. / 299.).sqrt();
    let expected = (0..300)
        .filter(|&i| {
            let diff = (i as f64 - 40.) / sd_numeric;
            let cat = if (i / 10) % 3 == 1 {
                0.
            } else {
                2. / sd_indicator.powi(2)
            };
            (diff * diff + cat).sqrt() <= radius
        })
        .count();
    let mut file = csv::Reader::from_path(out.join("test/predictions.csv")).unwrap();
    let header = file.headers().unwrap().clone();
    let field = |s: &str| header.iter().position(|k| k == s).unwrap();
    let rows = file.records().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows.len(), 3);
    for key in ["DI", "AOA", "LPD"] {
        assert_eq!(&rows[0][field(key)], &rows[1][field(key)]);
    }
    assert_eq!(rows[0][field("LPD")].parse::<usize>().unwrap(), expected);
    assert_eq!(&rows[0][field("AOA")], "1");
    assert_eq!(&rows[2][field("LPD")], "0");
    assert_eq!(info["scenarios"]["test"]["outside_univariate"], 1);
    assert_eq!(info["scenarios"]["test"]["outside"], 1);
}

#[test]
fn invalid_options_or_too_many_encoded_columns_leave_no_partial_fit() {
    let tmp = tempfile::tempdir().unwrap();
    for (levels, opts, code) in [
        (3, json!({"density":true}), "SDMFLOW_AOA_CATEGORICAL"),
        (
            3,
            json!({"pair_sample":99,"encode_factors":true}),
            "SDMFLOW_AOA_PAIR_SAMPLE",
        ),
        (25, json!({"encode_factors":true}), "SDMFLOW_AOA_COLUMNS"),
    ] {
        let mut cfg = table(tmp.path(), levels);
        cfg["aoa_options"] = opts;
        let p = serde_json::from_value(cfg).unwrap();
        let out = tmp.path().join("invalid");
        let err = project::execute(&p, &out).unwrap_err().to_string();
        assert!(err.contains(code), "{err}");
        assert!(!out.exists());
    }
}

#[test]
fn cold_fir_density_matches_actual_mask_and_does_not_change_the_fit() {
    let tmp = tempfile::tempdir().unwrap();
    let sample = tmp.path().join("sample");
    example::export(&sample).unwrap();
    let mut p = Project::load(&sample.join("project.json")).unwrap();
    p.models = vec!["GLM".into()];
    p.importance_reps = 0;
    p.aoa = true;
    let exact = tmp.path().join("exact");
    project::execute(&p, &exact).unwrap();
    assert!(!exact.join("current/LPD.tif").exists());
    let mut cfg = serde_json::to_value(&p).unwrap();
    cfg["aoa_options"] = json!({"density":true,"pair_sample":60000});
    let p = serde_json::from_value(cfg).unwrap();
    let out = tmp.path().join("density");
    project::execute(&p, &out).unwrap();
    assert_eq!(read(out.join("audit.json"))["reused_folds"], 5);
    assert_eq!(
        fs::read(out.join("models.json")).unwrap(),
        fs::read(exact.join("models.json")).unwrap()
    );
    let info = read(out.join("aoa.json"));
    let layers = read(out.join("current/layers.json"));
    assert!(layers["outputs"]
        .as_array()
        .unwrap()
        .contains(&json!("LPD")));
    let lpd = raster(&out.join("current/LPD.tif"));
    let probability = raster(&out.join("current/probability.tif"));
    let mask = raster(&out.join("current/AOA.tif"));
    assert_eq!(mask, raster(&exact.join("current/AOA.tif")));
    assert_eq!(lpd.len(), probability.len());
    let mut valid = 0;
    let mut total = 0;
    for ((n, y), support) in lpd.iter().zip(&probability).zip(&mask) {
        if *y == -9999. {
            assert_eq!(*n, -9999.);
            continue;
        }
        valid += 1;
        assert!(n.fract() == 0. && (0.0..=1234.).contains(n));
        assert_eq!(*n > 0., *support == 1.);
        total += *n as u64;
    }
    assert_eq!(valid, 5176);
    assert_eq!(info["scenarios"]["current"]["lpd_total"], total);
}

#[test]
fn strict_density_matches_cast_without_changing_the_area_boundary() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let mut rows = String::from("species,response,fold,a\n");
    for i in 0..80 {
        rows.push_str(&format!(
            "QA,{},{},{}\n",
            (i / 2) % 2,
            1 + (i / 4) % 2,
            i % 2
        ));
    }
    fs::write(root.join("train.csv"), rows).unwrap();
    fs::write(root.join("new.csv"), "a\n0\n1\n0.5\n").unwrap();
    for (rule, counts) in [("inclusive", [40, 40, 0]), ("strict", [0, 0, 0])] {
        let settings = json!({
            "observations":root.join("train.csv"),"table_columns":["a"],"response":"binary",
            "models":["GLM"],"cv":"user","weights":"uniform","workers":1,"importance_reps":0,
            "aoa":true,"aoa_options":{"density":true,"lpd_boundary":rule},
            "scenarios":{"novel":[root.join("new.csv")]}
        });
        let p: Project = serde_json::from_value(settings).unwrap();
        let out = root.join(rule);
        project::execute(&p, &out).unwrap();
        let meta = read(out.join("aoa.json"));
        assert_eq!(meta["lpd_boundary"], rule);
        assert_eq!(meta["lpd_radius"].as_f64(), Some(0.));
        let mut csv = csv::Reader::from_path(out.join("novel/predictions.csv")).unwrap();
        let data: Vec<std::collections::HashMap<String, String>> =
            csv.deserialize().map(Result::unwrap).collect();
        assert_eq!(data.len(), 3);
        for (i, r) in data.iter().enumerate() {
            assert_eq!(r["LPD"], counts[i].to_string());
            assert_eq!(r["AOA"], if i == 2 { "0" } else { "1" });
        }
    }
}
