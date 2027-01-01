use sdmflow_desktop::project::{enmeval::run, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tiff::{
    decoder::{Decoder, DecodingResult},
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};

fn options() -> Value {
    json!({"algorithm":"maxnet","partitions":"none","fc":["L","LQ"],"rm":[1.0],"output":"logistic","mess":true,"overlap":true,"predictions":true})
}
fn field(i: usize) -> (usize, usize, usize) {
    let a = (i * 17) % 131;
    let b = (i * 35) % 137;
    (
        a,
        b,
        usize::from((a < 43 && b > 70) || i.is_multiple_of(17)),
    )
}
fn table(root: &Path) -> Value {
    let mut samples = String::from("species,presence,a,b\n");
    for i in 0..120 {
        let (a, b, y) = field(i);
        samples.push_str(&format!("Example,{y},{a},{b}\n"));
    }
    let path = root.join("training.csv");
    fs::write(&path, samples).unwrap();
    let future = root.join("future.csv");
    fs::write(&future, "b,a,comment\n40,20,original\n-500,500,outside\n").unwrap();
    json!({"observations":path,"table_columns":["a","b"],"response":"binary","weights":"uniform",
        "enmeval":options(),"scenarios":{"future":[future]}})
}
fn execute(config: Value, root: &Path) {
    let p: Project = serde_json::from_value(config).unwrap();
    run(&p, root, &Progress::default()).unwrap();
}
fn values(file: &Path) -> Vec<f32> {
    let mut d = Decoder::new(fs::File::open(file).unwrap()).unwrap();
    assert_eq!(d.dimensions().unwrap(), (12, 10));
    match d.read_image().unwrap() {
        DecodingResult::F32(x) => x,
        _ => panic!("expected float32"),
    }
}
fn layer(p: &Path, v: &[f32]) {
    layer_on(p, v, 12, 10, 10.)
}
fn layer_on(p: &Path, v: &[f32], width: u32, height: u32, north: f64) {
    let mut enc = TiffEncoder::new(fs::File::create(p).unwrap()).unwrap();
    let mut img = enc.new_image::<Gray32Float>(width, height).unwrap();
    let tags = img.encoder();
    tags.write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
        .unwrap();
    tags.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 100., north, 0.][..])
        .unwrap();
    tags.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )
    .unwrap();
    tags.write_tag(Tag::GdalNodata, "-9999").unwrap();
    img.write_data(v).unwrap();
}
fn raster(root: &Path) -> Value {
    let path = root.join("obs.csv");
    let mut text = "species,presence,longitude,latitude\n".to_owned();
    for i in 0..96 {
        let (_, _, y) = field(i);
        text.push_str(&format!(
            "Example,{y},{}.5,{}.5\n",
            100 + i % 12,
            9 - i / 12
        ));
    }
    fs::write(&path, text).unwrap();
    let dir = root.join("vars");
    fs::create_dir(&dir).unwrap();
    let mut a = (0..120).map(|i| field(i).0 as f32).collect::<Vec<_>>();
    let mut b = (0..120).map(|i| field(i).1 as f32).collect::<Vec<_>>();
    b[119] = -9999.;
    layer(&root.join("a.tif"), &a);
    layer(&root.join("b.tif"), &b);
    a[10] = 500.;
    a[111] = -9999.;
    layer(&dir.join("a.tif"), &a);
    layer(&dir.join("b.tif"), &b);
    let mut mask = [1.; 120];
    mask[110] = 0.;
    layer(&root.join("mask.tif"), &mask);
    json!({"observations":path,"layers":[root.join("a.tif"),root.join("b.tif")],"response":"binary","weights":"uniform","mask":root.join("mask.tif"),
   "enmeval":options(),"scenarios":{"future":[dir.join("b.tif"),dir.join("a.tif")]}})
}

#[test]
fn table_preserves_input_rows_and_projected_columns_with_unclamped_mess() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("results");
    execute(table(d.path()), &out);
    let mut current = csv::Reader::from_path(out.join("current/predictions.csv")).unwrap();
    assert_eq!(
        current.headers().unwrap().iter().collect::<Vec<_>>(),
        ["source_row", "ENM001", "ENM002", "MESS"]
    );
    let rows = current.records().map(Result::unwrap).collect::<Vec<_>>();
    assert_eq!(rows.len(), 120);
    assert_eq!(&rows[0][0], "2");
    assert_eq!(&rows[119][0], "121");
    let future = csv::Reader::from_path(out.join("future/predictions.csv"))
        .unwrap()
        .records()
        .map(Result::unwrap)
        .collect::<Vec<_>>();
    assert_eq!(future.len(), 2);
    assert!(future[1][3].parse::<f64>().unwrap() < 0.);
    assert_eq!(
        csv::Reader::from_path(out.join("overlap.csv"))
            .unwrap()
            .records()
            .count(),
        2
    );
}

#[test]
fn grid_uses_mask_intersection_and_pair_specific_normalization() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("results");
    execute(raster(d.path()), &out);
    let meta: Value =
        serde_json::from_slice(&fs::read(out.join("current/layers.json")).unwrap()).unwrap();
    assert_eq!(meta["valid_pixels"], 118);
    assert_eq!(meta["outputs"], json!(["ENM001", "ENM002", "MESS"]));
    for k in ["1", "2"] {
        assert_eq!(meta["normalizers"][k]["cells"], 118);
        assert!(meta["normalizers"][k]["log_sum_exp"]
            .as_f64()
            .unwrap()
            .is_finite());
    }
    let mut now = values(&out.join("current/ENM001.tif"));
    let mut next = values(&out.join("future/ENM001.tif"));
    assert_eq!(now[110], -9999.);
    assert_eq!(now[119], -9999.);
    assert_eq!(next[111], -9999.);
    assert!(values(&out.join("future/MESS.tif"))[10] < 0.);
    let mut pair = csv::Reader::from_path(out.join("overlap.csv")).unwrap();
    let headings = pair.headers().unwrap().clone();
    let rows = pair.records().map(Result::unwrap).collect::<Vec<_>>();
    assert_eq!(rows.len(), 4);
    for v in now.iter_mut().chain(next.iter_mut()) {
        if *v == -9999. {
            *v = f32::NAN;
        }
    }
    let cross = rows
        .iter()
        .find(|r| &r[0] == "current" && &r[2] == "future" && &r[1] == "ENM001")
        .unwrap();
    let expected = sdmflow_engine::enm_stats::overlap(
        &now.into_iter().map(f64::from).collect::<Vec<_>>(),
        &next.into_iter().map(f64::from).collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(expected.n, 117);
    for (name, v) in [("D", expected.d), ("I", expected.i), ("cells", 117.)] {
        let col = headings.iter().position(|h| h == name).unwrap();
        assert!((cross[col].parse::<f64>().unwrap() - v).abs() < 1e-6);
    }
}

#[test]
fn environmental_similarity_maps_are_independent_for_each_held_group() {
    let d = tempfile::tempdir().unwrap();
    let mut p = raster(d.path());
    p["enmeval"] = json!({"algorithm":"bioclim","partitions":"randomkfold","kfolds":3,"mess":true,"mess_maps":true});
    let out = d.path().join("bygroup");
    execute(p, &out);
    for j in 1..=3 {
        let xs = values(&out.join(format!("current/MESS_fold{j:03}.tif")));
        assert_eq!(xs[110], -9999.);
        assert_eq!(xs[119], -9999.);
        assert!(xs.iter().any(|x| *x < 0. && *x > -9999.));
    }
    let meta: Value =
        serde_json::from_slice(&fs::read(out.join("current/layers.json")).unwrap()).unwrap();
    assert_eq!(meta["outputs"].as_array().unwrap().len(), 5);
    assert!(!meta.to_string().contains(d.path().to_str().unwrap()));
}

#[test]
fn automatic_background_does_not_depend_on_the_test_occurrence_or_exclude_occurrence_cells() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut cfg = raster(root);
    let mut content = "species,lon,lat\n".to_string();
    for i in 0..42 {
        content.push_str(&format!("Example,{}.5,{}.5\n", 100 + i % 12, 9 - i / 12))
    }
    fs::write(root.join("occ.csv"), content).unwrap();
    cfg["observations"] = json!(root.join("occ.csv"));
    cfg["evaluation"] = json!(root.join("held.csv"));
    cfg["response"] = json!("presence");
    cfg["background"] = json!(1000);
    cfg["enmeval"] = json!({"algorithm":"maxnet","fc":["L","LQ"],"rm":[1.],"partitions":"testing","predictions":false});
    for (i, score) in ["102.5", "108.5"].iter().enumerate() {
        fs::write(
            root.join("held.csv"),
            format!("species,lon,lat\nExample,{score},2.5\n"),
        )
        .unwrap();
        execute(cfg.clone(), &root.join(format!("job{i}")));
    }
    let a = root.join("job0");
    let b = root.join("job1");
    for filename in [
        "models/ENM001.json",
        "models/ENM002.json",
        "coefficients.csv",
    ] {
        assert_eq!(
            fs::read(a.join(filename)).unwrap(),
            fs::read(b.join(filename)).unwrap(),
            "test data changed {filename}"
        )
    }
    let info = |dir: &Path| {
        serde_json::from_slice::<Value>(&fs::read(dir.join("enmeval.json")).unwrap()).unwrap()
    };
    assert_eq!(info(&a)["background"], 118);
    assert_eq!(
        info(&a)["candidates"][0]["aicc"],
        info(&b)["candidates"][0]["aicc"]
    );
}

#[test]
fn sampling_bias_never_silently_uses_an_equal_background_likelihood() {
    let d = tempfile::tempdir().unwrap();
    let mut p = raster(d.path());
    p["response"] = json!("presence");
    p["bias_layer"] = json!(d.path().join("a.tif"));
    p["enmeval"]["aicc_domain"] = json!("background");
    let p: Project = serde_json::from_value(p).unwrap();
    let error = run(&p, &d.path().join("biased"), &Progress::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("SDMFLOW_ENM_BIASED_BACKGROUND"), "{error}");
}

#[test]
fn automatic_random_background_matches_enmeval_and_terra_in_original_row_order() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut csv = "species,lon,lat\n".to_string();
    let mut a = vec![];
    let mut b = vec![];
    for i in 0..320 {
        let u = ((i * 31 % 331) as f32 - 135.) / 10.;
        let v = ((i * 11 % 337) as f32 - 90.) / 10.;
        if u > 2. && v < 10. && i % 3 != 0 || i % 13 == 0 {
            csv.push_str(&format!("EnmSample,{}.5,{}.5\n", 100 + i % 20, 25 - i / 20))
        }
        a.push(u);
        b.push(v);
    }
    fs::write(root.join("occs.csv"), csv).unwrap();
    layer_on(&root.join("a.tif"), &a, 20, 16, 26.);
    layer_on(&root.join("b.tif"), &b, 20, 16, 26.);
    let cfg = json!({"observations":root.join("occs.csv"),"layers":[root.join("a.tif"),root.join("b.tif")],
        "background":90,"seed":42,"response":"presence","enmeval":{"algorithm":"maxnet","partitions":"randomkfold",
        "fc":["L","LQ"],"rm":[1.],"kfolds":4}});
    let target = root.join("job");
    execute(cfg, &target);
    let r: Value = serde_json::from_slice(&fs::read(target.join("enmeval.json")).unwrap()).unwrap();
    assert_eq!(r["occurrences"], 84);
    assert_eq!(r["background"], 90);
    assert_eq!(r["sampling"], "terra_1_8_93_memory");
    let rows = csv::Reader::from_path(target.join("groups.csv"))
        .unwrap()
        .records()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let bg = rows
        .iter()
        .skip(84)
        .take(16)
        .map(|row| row[5].parse::<u32>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        bg,
        [39, 32, 222, 57, 118, 157, 87, 271, 112, 97, 177, 92, 33, 257, 176, 14]
    );
    let auc = r["candidates"][0]["auc_val"]["avg"].as_f64().unwrap();
    assert!((auc - 0.730092592592593).abs() < 1e-12);
}
