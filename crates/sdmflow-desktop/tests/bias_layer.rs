use sdmflow_desktop::project::{self, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tiff::{
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};
fn layer(path: &Path, values: &[f32; 80]) {
    let mut encoder = TiffEncoder::new(fs::File::create(path).unwrap()).unwrap();
    let mut image = encoder.new_image::<Gray32Float>(10, 8).unwrap();
    let d = image.encoder();
    d.write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
        .unwrap();
    d.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 100., 8., 0.][..])
        .unwrap();
    d.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )
    .unwrap();
    d.write_tag(Tag::GdalNodata, "-9999").unwrap();
    image.write_data(values).unwrap();
}
fn fixture(root: &Path) -> Project {
    let mut csv = "species,lon,lat\n".to_owned();
    for i in 0..10 {
        csv.push_str(&format!("sp,{}.5,7.5\n", 100 + i));
    }
    fs::write(root.join("obs.csv"), csv).unwrap();
    layer(
        &root.join("bio.tif"),
        &std::array::from_fn(|i| if i == 16 { -9999. } else { i as f32 }),
    );
    let mut w = [0.; 80];
    w[0..10].fill(1e20);
    w[10..17].fill(1e20);
    w[17..19].fill(-9999.);
    w[20..64].fill(1.);
    layer(&root.join("effort.tif"), &w);
    let mut mask = [1.; 80];
    mask[10] = 0.;
    layer(&root.join("mask.tif"), &mask);
    fs::write(
        root.join("eval.csv"),
        "species,response,lon,lat\nsp,0,101.5,6.5\nsp,1,102.5,6.5\n",
    )
    .unwrap();
    fs::write(root.join("project.json"),json!({
        "observations":"obs.csv","evaluation":"eval.csv","response":"presence","layers":["bio.tif"],
        "mask":"mask.tif","bias_layer":"effort.tif","models":["GLM"],"seed":42,"pa_seed":83,
        "folds":2,"background":10,"importance_reps":0
    }).to_string()).unwrap();
    Project::load(&root.join("project.json")).unwrap()
}
fn selected(path: &Path) -> Vec<u32> {
    let mut ids = Vec::new();
    for row in csv::Reader::from_path(path.join("background.csv"))
        .unwrap()
        .records()
    {
        let row = row.unwrap();
        if &row[4] == "0" {
            assert_eq!(&row[6], "biased_grid");
            ids.push(row[0].parse().unwrap());
        }
    }
    ids.sort_unstable();
    ids
}
fn read(p: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}

#[test]
fn weighted_background_is_distinct_reproducible_and_excludes_reserved_and_masked_cells() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut p = fixture(root);
    let check = root.join("prepared");
    project::prepare(&p, &check, &Progress::default()).unwrap();
    let mut ids = selected(&check);
    assert_eq!(ids.len(), 10);
    ids.dedup();
    assert_eq!(ids.len(), 10);
    assert_eq!(&ids[..3], &[13, 14, 15]);
    assert!(ids[3..].iter().all(|&i| (20..64).contains(&i)));
    let model = root.join("model");
    project::execute(&p, &model).unwrap();
    assert_eq!(selected(&model), ids);
    let audit = read(model.join("bias.json"));
    assert_eq!(audit["seed"], 83);
    assert_eq!(audit["retained_background"], 10);
    assert_eq!(audit["replacement"], false);
    assert_eq!(read(model.join("models.json"))["variables"], json!(["bio"]));
    let hash = read(model.join("audit.json"))["input_sha256"]
        [p.bias_layer.as_ref().unwrap().to_str().unwrap()]
    .clone();
    assert!(hash.is_string());
    assert_eq!(audit["source_sha256"], hash);
    assert_eq!(
        csv::Reader::from_path(model.join("bias.csv"))
            .unwrap()
            .records()
            .count(),
        10
    );
    p.pa_seed = Some(84);
    let other = root.join("other");
    project::prepare(&p, &other, &Progress::default()).unwrap();
    assert_ne!(selected(&other), ids);
}

#[test]
fn source_change_invalidates_fits_but_portable_copies_keep_the_original_bias() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = fixture(root);
    let first = root.join("first");
    project::execute(&p, &first).unwrap();
    let portable = root.join("portable");
    project::export_portable(&first, &portable, &Progress::default()).unwrap();
    let copied = Project::load(&portable.join("project.json")).unwrap();
    let copy = copied.bias_layer.unwrap();
    assert!(copy.starts_with(&portable));
    let path = p.bias_layer.as_deref().unwrap();
    assert_eq!(fs::read(&copy).unwrap(), fs::read(path).unwrap());
    let mut next = [0.; 80];
    next[50..60].fill(1.);
    layer(path, &next);
    let second = root.join("second");
    project::execute(&p, &second).unwrap();
    assert_eq!(selected(&second), (50..60).collect::<Vec<_>>());
    assert_eq!(read(second.join("audit.json"))["reused_folds"], 0);
    assert_eq!(read(second.join("audit.json"))["reused_full"], 0);
    assert_ne!(fs::read(&copy).unwrap(), fs::read(path).unwrap());
}

#[test]
fn invalid_bias_values_designs_and_model_leakage_are_blocked() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = fixture(root);
    for (field, change) in [
        ("reference_sampling", json!(true)),
        ("pseudo_absence", json!("disk")),
        ("pseudo_absence", json!("sre")),
        ("aggregation", json!(2)),
        ("bias_layer", json!(p.layers[0])),
    ] {
        let mut raw = serde_json::to_value(&p).unwrap();
        raw[field] = change;
        let cfg = serde_json::from_value(raw).unwrap();
        let msg = project::execute(&cfg, &root.join("bad"))
            .unwrap_err()
            .to_string();
        assert!(msg.contains("SDMFLOW_BIAS"), "{msg}");
        assert!(!root.join("bad").exists());
    }
    for (value, code) in [
        (0., "SDMFLOW_BIAS_INSUFFICIENT"),
        (-3., "SDMFLOW_BIAS_NEGATIVE"),
    ] {
        layer(p.bias_layer.as_deref().unwrap(), &[value; 80]);
        let reason = project::prepare(&p, &root.join("bad"), &Progress::default())
            .unwrap_err()
            .to_string();
        assert!(reason.contains(code), "{reason}");
        assert!(!root.join("bad").exists());
    }
}
