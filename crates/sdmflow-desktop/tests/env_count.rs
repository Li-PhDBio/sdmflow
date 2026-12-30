use sdmflow_desktop::project::{prepare, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn config(dir: &Path) -> Value {
    let file = dir.join("occ.csv");
    let mut text = String::from("species,response,a,b\n");
    for a in [0., 0.4, 0.9, 1., 1.1, 1.8, 2., 2.3, 2.9, 3., 3.6, 4.] {
        text.push_str(&format!("X,1,{a},{}\n", a * 2.));
    }
    for a in [-8, -6, -5, 5, 7, 8] {
        text.push_str(&format!("X,0,{a},{a}\n"));
    }
    fs::write(&file, text).unwrap();
    json!({"observations":file,"response":"binary","table_columns":["a","b"],"models":["GLM"],"cv":"kfold","folds":2,"env_filter":[{"variable":"a","bins":4,"range":[0,4]}]})
}
fn run(v: &Value, out: &Path) -> Result<Value, String> {
    let p: Project = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    prepare(&p, out, &Progress::default()).map_err(|e| e.to_string())?;
    let b = fs::read(out.join("environment_bins.json")).map_err(|e| e.to_string())?;
    Ok(serde_json::from_slice(&b).unwrap())
}
fn ledger(dir: &Path) -> Vec<csv::StringRecord> {
    csv::Reader::from_path(dir.join("environment_bins.csv"))
        .unwrap()
        .records()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn explicit_axes_include_the_maximum_and_do_not_filter_absences() {
    let d = tempfile::tempdir().unwrap();
    let mut p = config(d.path());
    p["env_filter"]
        .as_array_mut()
        .unwrap()
        .push(json!({"variable":"b","bins":2,"range":[0,8]}));
    let before = fs::read(d.path().join("occ.csv")).unwrap();
    let dest = d.path().join("check");
    let audit = run(&p, &dest).unwrap();
    assert_eq!(audit["axes"][0]["boundaries"], json!([0., 1., 2., 3., 4.]));
    assert_eq!(audit["axes"][1]["boundaries"], json!([0., 4., 8.]));
    assert_eq!(audit["rows_before"], 18);
    assert_eq!(audit["rows_after"], 10);
    assert_eq!(audit["presences_before"], 12);
    assert_eq!(audit["presences_after"], 4);
    assert_eq!(audit["removed"], 8);
    let rows = ledger(&dest);
    assert_eq!(rows.len(), 12);
    for (i, r) in rows.iter().enumerate() {
        assert_eq!(r[0].parse::<usize>().unwrap(), i + 2);
        assert_eq!(r[3].parse::<usize>().unwrap(), 2 + 3 * (i / 3));
        assert_eq!(&r[2], if i % 3 == 0 { "kept" } else { "removed" });
        assert_eq!(r[4].parse::<usize>().unwrap(), i / 3);
    }
    assert_eq!(fs::read(d.path().join("occ.csv")).unwrap(), before);
    assert_eq!(
        csv::Reader::from_path(dest.join("samples.csv"))
            .unwrap()
            .records()
            .count(),
        10
    );
}
#[test]
fn seeded_selection_is_stable_and_works_with_fixed_width() {
    let d = tempfile::tempdir().unwrap();
    let mut p = config(d.path());
    p["env_keep"] = json!("seeded");
    p["env_filter"]
        .as_array_mut()
        .unwrap()
        .push(json!({"variable":"b","width":4.}));
    let mut sets = vec![];
    for (j, seed) in [42, 42, 314, 2718].into_iter().enumerate() {
        p["seed"] = json!(seed);
        let out = d.path().join(format!("run{j}"));
        let audit = run(&p, &out).unwrap();
        assert_eq!(audit["seed"], seed);
        let rows = ledger(&out);
        let kept = rows
            .iter()
            .filter(|r| &r[2] == "kept")
            .map(|r| r[0].to_string())
            .collect::<Vec<_>>();
        // a=4 stays in the final counted bin, while b=8 starts a new physical-width bin.
        assert_eq!(kept.len(), 5);
        assert_eq!(&rows[11][4], "3");
        assert_eq!(&rows[11][5], "2");
        assert_eq!(&rows[11][2], "kept");
        assert!(rows.iter().all(|r| kept.iter().any(|x| x == &r[3])));
        sets.push(kept);
    }
    assert_eq!(sets[0], sets[1]);
    assert!(sets.iter().any(|s| s != &sets[0]));
}

#[test]
fn invalid_counts_ranges_and_selection_do_not_silently_fallback() {
    let d = tempfile::tempdir().unwrap();
    let mut p = config(d.path());
    for axis in [
        json!({"bins":0,"range":[0,4]}),
        json!({"bins":4}),
        json!({"bins":10001,"range":[0,4]}),
        json!({"bins":4,"range":[4,4]}),
        json!({"bins":4,"range":[0,2]}),
        json!({"bins":4,"range":[0,4],"width":1}),
    ] {
        p["env_filter"][0] = axis;
        p["env_filter"][0]["variable"] = json!("a");
        let e = run(&p, &d.path().join("bad")).unwrap_err();
        assert!(e.contains("SDMFLOW_ENV_BIN"), "{e}");
    }
    p = config(d.path());
    p["env_keep"] = json!("bad");
    assert!(run(&p, &d.path().join("bad"))
        .unwrap_err()
        .contains("SDMFLOW_ENV_BIN"));
}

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
fn raster_project(root: &Path) -> Value {
    let path = root.join("points.csv");
    let mut input = String::from("species,lon,lat\n");
    for i in 100..110 {
        input.push_str(&format!("X,{i}.5,7.5\n"));
    }
    fs::write(&path, input).unwrap();
    let mut bio = std::array::from_fn(|i| (i % 10) as f32);
    bio[27] = 12.;
    bio[78] = 100.;
    bio[79] = 200.;
    layer(&root.join("bio.tif"), &bio);
    let mut cov = std::array::from_fn(|i| i as f32);
    cov[79] = -9999.;
    layer(&root.join("cov.tif"), &cov);
    let mut mask = [1.; 80];
    mask[78] = 0.;
    layer(&root.join("mask.tif"), &mask);
    let mut effort = [0.; 80];
    effort[..10].fill(1e20);
    effort[10..20].fill(1.);
    effort[78..].fill(1e20);
    layer(&root.join("effort.tif"), &effort);
    json!({"observations":path,"response":"presence","layers":[root.join("bio.tif"),root.join("cov.tif")],"models":["GLM"],
      "mask":root.join("mask.tif"),"bias_layer":root.join("effort.tif"),"folds":2,"background":10,"env_filter":[{"variable":"bio","bins":4}]})
}

#[test]
fn accessible_extent_intersects_all_predictors_and_mask_not_effort() {
    let d = tempfile::tempdir().unwrap();
    let mut p = raster_project(d.path());
    let out = d.path().join("prepared");
    let audit = run(&p, &out).unwrap();
    assert_eq!(audit["valid_cells"], 78);
    assert_eq!(audit["axes"][0]["boundaries"], json!([0., 3., 6., 9., 12.]));
    assert_eq!(audit["presences_after"], 4);
    let mut pa = csv::Reader::from_path(out.join("background.csv"))
        .unwrap()
        .records()
        .map(Result::unwrap)
        .filter(|r| &r[4] == "0")
        .map(|r| r[0].parse::<usize>().unwrap())
        .collect::<Vec<_>>();
    pa.sort_unstable();
    assert_eq!(pa, (10..20).collect::<Vec<_>>());
    p["env_filter"][0]["range"] = json!([0, 4]);
    assert!(run(&p, &d.path().join("bad"))
        .unwrap_err()
        .contains("SDMFLOW_ENV_BIN"));
}

#[test]
fn negative_effort_checked_only_in_the_masked_valid_domain_before_occupancy() {
    let d = tempfile::tempdir().unwrap();
    let mut p = raster_project(d.path());
    p["env_filter"] = json!([]);
    let mut effort = [1.; 80];
    effort[78] = -42.;
    effort[79] = -53.;
    layer(&d.path().join("effort.tif"), &effort);
    let cfg: Project = serde_json::from_value(p.clone()).unwrap();
    prepare(&cfg, &d.path().join("ok"), &Progress::default()).unwrap();
    effort[0] = -1.;
    layer(&d.path().join("effort.tif"), &effort);
    let issue = prepare(&cfg, &d.path().join("negative"), &Progress::default())
        .unwrap_err()
        .to_string();
    assert!(
        issue.contains("SDMFLOW_BIAS_NEGATIVE") && issue.contains("像元 0"),
        "{issue}"
    );
}

#[test]
fn exported_accessible_mask_binds_training_extent_and_effort() {
    use sdmflow_desktop::geography::accessible_area;
    let d = tempfile::tempdir().unwrap();
    let mut p = raster_project(d.path());
    let cfg: Project = serde_json::from_value(p.clone()).unwrap();
    let area = d.path().join("area.tif");
    let meta = accessible_area(
        &cfg,
        &json!({"method":"bbox","bounds":[100.,6.,110.,8.]}),
        &area,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!(meta["included_cells"], 20);
    assert_eq!(meta["accepted_rows"], 10);
    p["observations"] = json!(d.path().join("accepted.csv"));
    p["mask"] = json!(area);
    let mut effort = [1e20; 80];
    effort[10..20].fill(1.);
    layer(&d.path().join("effort.tif"), &effort);
    let out = d.path().join("area_check");
    let audit = run(&p, &out).unwrap();
    assert_eq!(audit["valid_cells"], 20);
    assert_eq!(
        audit["axes"][0]["boundaries"],
        json!([0., 2.25, 4.5, 6.75, 9.])
    );
    let rows = csv::Reader::from_path(out.join("background.csv"))
        .unwrap()
        .records()
        .map(Result::unwrap)
        .filter(|r| &r[4] == "0")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 10);
    assert!(rows
        .iter()
        .all(|r| (10..20).contains(&r[0].parse::<usize>().unwrap())));
}

#[test]
fn prepared_validated_and_fitted_jobs_publish_identical_environment_audits() {
    use sdmflow_desktop::project::{evaluate_folds, execute};
    let d = tempfile::tempdir().unwrap();
    let mut p = config(d.path());
    p["models"] = json!(["SRE"]);
    p["importance_reps"] = json!(0);
    let cfg: Project = serde_json::from_value(p.clone()).unwrap();
    let planned = d.path().join("prepared");
    let valid = d.path().join("validation");
    let fitted = d.path().join("fitted");
    run(&p, &planned).unwrap();
    evaluate_folds(&cfg, &valid, &Progress::default()).unwrap();
    execute(&cfg, &fitted).unwrap();
    for name in ["environment_bins.json", "environment_bins.csv"] {
        let orig = fs::read(planned.join(name)).unwrap();
        assert_eq!(orig, fs::read(fitted.join(name)).unwrap());
        assert_eq!(orig, fs::read(valid.join(name)).unwrap());
    }
}

#[test]
fn cross_validation_repetitions_do_not_redraw_environmental_representatives() {
    let d = tempfile::tempdir().unwrap();
    let mut p = config(d.path());
    p["cv"] = json!("random");
    p["training_fraction"] = json!(0.7);
    p["env_keep"] = json!("seeded");
    p["seed"] = json!(42);
    p["cv_repetitions"] = json!(3);
    let cfg: Project = serde_json::from_value(p).unwrap();
    let dest = d.path().join("repeats");
    prepare(&cfg, &dest, &Progress::default()).unwrap();
    let first = ledger(&dest.join("PA1_RUN1"));
    for i in 2..=3 {
        let job = dest.join(format!("PA1_RUN{i}"));
        assert_eq!(ledger(&job), first);
        let a: Value =
            serde_json::from_slice(&fs::read(job.join("environment_bins.json")).unwrap()).unwrap();
        assert_eq!(a["seed"], 42);
    }
}

#[test]
fn a_declared_environment_seed_is_independent_of_model_seed() {
    let d = tempfile::tempdir().unwrap();
    let mut p = config(d.path());
    p["env_keep"] = json!("seeded");
    p["env_seed"] = json!(314);
    p["seed"] = json!(42);
    let a = d.path().join("a");
    let b = d.path().join("b");
    assert_eq!(run(&p, &a).unwrap()["seed"], 314);
    p["seed"] = json!(2718);
    assert_eq!(run(&p, &b).unwrap()["seed"], 314);
    assert_eq!(ledger(&a), ledger(&b));
    p["env_seed"] = json!(0);
    assert!(run(&p, &d.path().join("zero"))
        .unwrap_err()
        .contains("SDMFLOW_ENV_BIN_KEEP"));
    p["env_seed"] = json!(314);
    p["env_keep"] = json!("first");
    assert!(run(&p, &d.path().join("unused"))
        .unwrap_err()
        .contains("SDMFLOW_ENV_BIN_KEEP"));
}
