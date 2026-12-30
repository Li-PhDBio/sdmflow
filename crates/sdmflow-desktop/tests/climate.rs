use sdmflow_desktop::atlas::Atlas;
use sdmflow_desktop::project::{execute, project_batch, restore, Progress, Project};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    path::Path,
};
use tiff::{
    decoder::{Decoder, DecodingResult},
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};

const OUTPUTS: [&str; 9] = [
    "mean",
    "total_variance",
    "gcm_variance",
    "sdm_variance",
    "interaction_variance",
    "gcm_share",
    "sdm_share",
    "interaction_share",
    "zero_variance",
];

fn layer(file: &Path, west: f64, values: &[f32]) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut tiff = TiffEncoder::new(File::create(file).unwrap()).unwrap();
    let mut image = tiff.new_image::<Gray32Float>(4, 4).unwrap();
    image.rows_per_strip(2).unwrap();
    let tags = image.encoder();
    tags.write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
        .unwrap();
    tags.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., west, 45., 0.][..])
        .unwrap();
    tags.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )
    .unwrap();
    tags.write_tag(Tag::GdalNodata, "-9999").unwrap();
    image.write_data(values).unwrap();
}
fn values(root: &Path, stem: &str) -> Vec<f64> {
    let mut reader = Decoder::new(File::open(root.join(format!("{stem}.tif"))).unwrap()).unwrap();
    match reader.read_image().unwrap() {
        DecodingResult::F32(data) => data.into_iter().map(f64::from).collect(),
        _ => panic!("Float32 expected"),
    }
}
fn fixture(root: &Path) -> Value {
    let mut csv = String::from("species,response,fold,temp\n");
    for i in 0..60 {
        csv.push_str(&format!(
            "test,{},{},{i}\n",
            usize::from(i >= 30),
            i % 2 + 1
        ));
    }
    let input = root.join("obs.csv");
    fs::write(&input, csv).unwrap();
    let a = root.join("a/temp.tif");
    let b = root.join("b/temp.tif");
    let mut va: [f32; 16] = std::array::from_fn(|i| i as f32 * 4.);
    let mut vb: [f32; 16] = std::array::from_fn(|i| 60. - i as f32 * 3.);
    va[3] = -9999.;
    vb[6] = -9999.;
    layer(&a, 10., &va);
    layer(&b, 10., &vb);
    json!({"observations":input,"response":"binary","table_columns":["temp"],"models":["GLM","SRE"],"cv":"user","folds":2,"weights":"uniform","importance_reps":0,
        "scenarios":{"sceneA":[a],"sceneB":[b]},
        "climate_groups":[{"name":"比较一","period":"2041-2060","pathway":"SSP245","scenarios":{"GCM1":"sceneA","GCM2":"sceneB"},"models":["GLM","SRE"]}]})
}
fn run(cfg: &Value, target: &Path) -> Result<(), String> {
    let p: Project = serde_json::from_value(cfg.clone()).map_err(|e| e.to_string())?;
    execute(&p, target).map(|_| ()).map_err(|e| e.to_string())
}
fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-7 * expected.abs().max(1e-12),
        "{actual} vs {expected}"
    );
}

#[test]
fn balanced_components_match_independent_two_by_two_contrasts() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cfg = fixture(root);
    let out = root.join("active");
    run(&cfg, &out).unwrap();
    let unc = out.join("uncertainty");
    let index = read(unc.join("index.json"));
    let item = &index["groups"][0];
    assert_eq!(index["metadata_source"], "user_declared");
    assert_eq!(item["common_cells"], 14);
    assert_eq!(item["name"], "比较一");
    assert_eq!(item["period"], "2041-2060");
    assert_eq!(item["pathway"], "SSP245");
    let projected =
        ["sceneA/GLM", "sceneA/SRE", "sceneB/GLM", "sceneB/SRE"].map(|f| values(&out, f));
    let folder = unc.join("G001");
    let raw = OUTPUTS.map(|s| values(&folder, s));
    let mut area = 0.;
    let mut sums = [0.; 5];
    for i in 0..16 {
        if matches!(i, 3 | 6) {
            assert!(raw.iter().all(|values| values[i] == -9999.));
            continue;
        }
        let [a, b, c, d] = std::array::from_fn(|j| projected[j][i]);
        let mean = (a + b + c + d) * 0.25;
        let total = [a, b, c, d].iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 4.;
        let expected = [
            mean,
            total,
            ((a + b - c - d) / 4.).powi(2),
            ((a - b + c - d) / 4.).powi(2),
            ((a - b - c + d) / 4.).powi(2),
        ];
        let north = (45. - (i / 4) as f64).to_radians();
        let cell = 6371.0088_f64.powi(2)
            * 1_f64.to_radians()
            * (north.sin() - (north - 1_f64.to_radians()).sin());
        area += cell;
        for j in 0..5 {
            close(raw[j][i], expected[j]);
            sums[j] += cell * expected[j];
        }
        close(raw[2][i] + raw[3][i] + raw[4][i], raw[1][i]);
        if total > 0. {
            for j in 0..3 {
                close(raw[j + 5][i], expected[j + 2] / total);
            }
            close(raw[5][i] + raw[6][i] + raw[7][i], 1.);
            assert_eq!(raw[8][i], 0.);
        } else {
            assert!(raw[5..8].iter().all(|v| v[i] == -9999.));
            assert_eq!(raw[8][i], 1.);
        }
    }
    close(item["area_km2"].as_f64().unwrap(), area);
    for j in 0..5 {
        close(item[OUTPUTS[j]].as_f64().unwrap(), sums[j] / area);
    }
    for j in 0..3 {
        close(
            item[OUTPUTS[j + 5]].as_f64().unwrap(),
            sums[j + 2] / sums[1],
        );
    }
    assert!(item["max_closure_error"].as_f64().unwrap() < 1e-12);
    let atlas = Atlas::scan(&out).unwrap();
    assert_eq!(
        atlas
            .entries
            .iter()
            .filter(|v| v.path.starts_with(&folder))
            .count(),
        9
    );
    let mut table = csv::Reader::from_path(unc.join("components.csv")).unwrap();
    assert_eq!(table.headers().unwrap().get(1), Some("name"));
    let entries = table.records().map(Result::unwrap).collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    assert_eq!(&entries[0][1], "比较一");
    assert!(restore(&out).unwrap().is_some());
    let mut baseline = cfg.clone();
    baseline.as_object_mut().unwrap().remove("climate_groups");
    run(&baseline, &root.join("base")).unwrap();
    assert!(!root.join("base/uncertainty").exists());
    for file in [
        "models.json",
        "samples.csv",
        "sceneA/GLM.tif",
        "sceneB/SRE.tif",
    ] {
        assert_eq!(
            fs::read(out.join(file)).unwrap(),
            fs::read(root.join("base").join(file)).unwrap()
        );
    }
    fs::write(folder.join("total_variance.tif"), b"changed").unwrap();
    assert!(restore(&out).is_err());
}

#[test]
fn constant_predictions_leave_variance_shares_undefined() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = fixture(root);
    cfg["models"] = json!(["CTA", "SRE"]);
    cfg["climate_groups"][0]["models"] = cfg["models"].clone();
    for dir in ["a", "b"] {
        layer(&root.join(dir).join("temp.tif"), 10., &[1.; 16]);
    }
    let out = root.join("constant");
    run(&cfg, &out).unwrap();
    let folder = out.join("uncertainty/G001");
    assert_eq!(values(&folder, "total_variance"), [0.; 16]);
    assert_eq!(values(&folder, "zero_variance"), [1.; 16]);
    for name in ["gcm_share", "sdm_share", "interaction_share"] {
        assert_eq!(values(&folder, name), [-9999.; 16]);
    }
    let idx = read(out.join("uncertainty/index.json"));
    let item = &idx["groups"][0];
    assert_eq!(item["status"], "zero_variance");
    assert_eq!(item["zero_variance_cells"], 16);
    assert!(item["interaction_share"].is_null());
}

#[test]
fn invalid_unbalanced_or_ambiguous_declarations_do_not_publish() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cfg = fixture(root);
    let group = cfg["climate_groups"][0].clone();
    for (field, bad) in [
        ("models", json!(["GLM"])),
        ("models", json!(["GLM", "GLM"])),
        ("models", json!(["GLM", "DNN"])),
        ("period", json!("")),
        ("pathway", json!("  ")),
        ("name", json!("../escape")),
        ("scenarios", json!({"a":"sceneA"})),
        ("scenarios", json!({"a":"sceneA","A":"sceneB"})),
        ("scenarios", json!({"a":"sceneA","b":"sceneA"})),
        ("scenarios", json!({"a":"sceneA","b":"missing"})),
    ] {
        let mut p = cfg.clone();
        p["climate_groups"][0][field] = bad;
        let out = root.join("bad");
        assert!(run(&p, &out).unwrap_err().contains("SDMFLOW_CLIMATE"));
        assert!(!out.exists());
    }
    let mut p = cfg.clone();
    p["climate_groups"] = json!([group, group]);
    assert!(run(&p, &root.join("duplicate")).is_err());
    p = cfg.clone();
    p["scenarios"]["uncertainty"] = json!([root.join("b/temp.tif")]);
    assert!(run(&p, &root.join("reserved")).is_err());
    p = cfg.clone();
    p["cv_repetitions"] = json!(2);
    assert!(run(&p, &root.join("repeat"))
        .unwrap_err()
        .contains("SDMFLOW_CLIMATE"));
    let settings: Project = serde_json::from_value(cfg).unwrap();
    assert!(project_batch(
        &root.join("missing-source"),
        &settings,
        &root.join("archived"),
        &Progress::default()
    )
    .unwrap_err()
    .to_string()
    .contains("SDMFLOW_CLIMATE_ARCHIVE"));
}

#[test]
fn incompatible_grids_and_empty_intersections_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cfg = fixture(root);
    let out = root.join("mismatch");
    layer(&root.join("b/temp.tif"), 10.1, &[0.; 16]);
    assert!(run(&cfg, &out)
        .unwrap_err()
        .contains("SDMFLOW_CLIMATE_GRID"));
    assert!(!out.exists());
    let a: [f32; 16] = std::array::from_fn(|i| if i < 8 { 1. } else { -9999. });
    let b: [f32; 16] = std::array::from_fn(|i| if i >= 8 { 1. } else { -9999. });
    layer(&root.join("a/temp.tif"), 10., &a);
    layer(&root.join("b/temp.tif"), 10., &b);
    assert!(run(&cfg, &out)
        .unwrap_err()
        .contains("SDMFLOW_CLIMATE_EMPTY"));
    assert!(!out.exists());
}

// Independent pairwise-difference identity: population variance = sum_{i<j}(xi-xj)^2 / n^2.
fn pair_variance(values: &[f64]) -> f64 {
    let mut distances = 0.;
    for (j, x) in values.iter().enumerate() {
        for earlier in &values[..j] {
            distances += (x - earlier).powi(2);
        }
    }
    distances / (values.len() as f64).powi(2)
}

#[test]
fn continuous_three_by_two_projection_is_invariant_to_the_order_of_sdm_columns() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut cfg = fixture(root);
    let mut csv = String::from("species,response,fold,temp\n");
    for i in 0..60 {
        let abundance = 10. + (i % 11) as f64 + 0.5 * i as f64;
        csv.push_str(&format!("test,{abundance},{},{i}\n", i % 2 + 1));
    }
    fs::write(root.join("obs.csv"), csv).unwrap();
    let c = root.join("c/temp.tif");
    let mut vc: [f32; 16] = std::array::from_fn(|i| ((i * 7) % 48) as f32);
    vc[8] = -9999.;
    layer(&c, 10., &vc);
    cfg["response"] = json!("abundance");
    cfg["models"] = json!(["GLM", "CTA"]);
    cfg["scenarios"]["sceneC"] = json!([c]);
    let mut group = cfg["climate_groups"][0].clone();
    group["models"] = cfg["models"].clone();
    group["scenarios"]["GCM3"] = json!("sceneC");
    let mut reversed = group.clone();
    reversed["name"] = json!("反序");
    reversed["models"] = json!(["CTA", "GLM"]);
    cfg["climate_groups"] = json!([group, reversed]);
    let out = root.join("numeric");
    run(&cfg, &out).unwrap();
    let unc = out.join("uncertainty");
    let a = unc.join("G001");
    let b = unc.join("G002");
    let index = read(unc.join("index.json"));
    assert_eq!(index["groups"][0]["n_gcm"], 3);
    assert_eq!(index["groups"][0]["n_sdm"], 2);
    assert_eq!(index["groups"][0]["common_cells"], 13);
    let raw = OUTPUTS.map(|name| values(&a, name));
    let reverse = OUTPUTS.map(|name| values(&b, name));
    let projected = [
        "sceneA/GLM",
        "sceneA/CTA",
        "sceneB/GLM",
        "sceneB/CTA",
        "sceneC/GLM",
        "sceneC/CTA",
    ]
    .map(|name| values(&out, name));
    for i in 0..16 {
        if [3, 6, 8].contains(&i) {
            assert!(raw.iter().all(|band| band[i] == -9999.));
            continue;
        }
        let v: [f64; 6] = std::array::from_fn(|j| projected[j][i]);
        let average = [(v[0] + v[1]) / 2., (v[2] + v[3]) / 2., (v[4] + v[5]) / 2.];
        let effects = [v[0] - v[1], v[2] - v[3], v[4] - v[5]];
        let sdm = [(v[0] + v[2] + v[4]) / 3., (v[1] + v[3] + v[5]) / 3.];
        let expected = [
            v.iter().sum::<f64>() / 6.,
            pair_variance(&v),
            pair_variance(&average),
            pair_variance(&sdm),
            pair_variance(&effects) / 4.,
        ];
        for j in 0..5 {
            close(raw[j][i], expected[j]);
            close(reverse[j][i], expected[j]);
        }
    }
}

#[test]
fn duplicate_gcm_keys_and_multiplication_limits_are_not_silently_accepted() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = fixture(tmp.path());
    let raw = cfg
        .to_string()
        .replace("\"GCM2\":\"sceneB\"", "\"GCM1\":\"sceneB\"");
    assert!(serde_json::from_str::<Project>(&raw)
        .unwrap_err()
        .to_string()
        .contains("SDMFLOW_CLIMATE_DUPLICATE_GCM"));
    let mut capped = cfg.clone();
    let group = &cfg["climate_groups"][0];
    capped["climate_groups"] = json!(vec![group; 9]);
    assert!(run(&capped, &tmp.path().join("many"))
        .unwrap_err()
        .contains("SDMFLOW_CLIMATE_LIMIT"));
    let mut crossed = cfg.clone();
    let mut climates = json!({});
    for i in 1..=15 {
        climates[format!("m{i}")] = json!(format!("s{i}"));
    }
    crossed["climate_groups"][0]["scenarios"] = climates;
    crossed["climate_groups"][0]["models"] = json!(["GLM", "SRE", "CTA", "RF", "RFd"]);
    assert!(run(&crossed, &tmp.path().join("cross"))
        .unwrap_err()
        .contains("SDMFLOW_CLIMATE_COUNT"));
}
