//! Export copies are derived from final predictions. The unmodified precision
//! feeds thresholds, maps and range diagnostics.
use sdmflow_desktop::{
    atlas::Atlas,
    project::{self, Progress, Project},
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tiff::{
    decoder::{Decoder, DecodingResult},
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};

const NA: f32 = -9999.;
fn read(file: PathBuf) -> Value {
    serde_json::from_slice(&fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display())))
        .unwrap()
}
fn model(root: &Path, response: &str) -> Project {
    let file = root.join("training.csv");
    let mut rows = String::from("species,response,fold,a\n");
    for i in 0..120 {
        let value = match response {
            "binary" => f64::from(i >= 60),
            "relative" => (i % 10) as f64 / 10.,
            "count" => (i / 10) as f64,
            "ordinal" | "multiclass" => (i / 40) as f64,
            _ => (i % 10) as f64 / 3.,
        };
        rows.push_str(&format!("sp,{value},{},{i}\n", i % 3 + 1));
    }
    fs::write(&file, rows).unwrap();
    serde_json::from_value(json!({"observations":file,"models":["CTA"],"response":response,
        "table_columns":["a"],"cv":"user","weights":"uniform","importance_reps":0,"workers":1,"ensemble":"EMmean"})).unwrap()
}
fn layer(file: &Path, values: &[f32]) {
    let mut e = TiffEncoder::new(fs::File::create(file).unwrap()).unwrap();
    let mut image = e.new_image::<Gray32Float>(values.len() as u32, 1).unwrap();
    let d = image.encoder();
    d.write_tag(Tag::ModelPixelScaleTag, &[0.5, 0.5, 0.][..])
        .unwrap();
    d.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 100., 20., 0.][..])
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
fn pixels(path: &Path) -> DecodingResult {
    let mut decoder = Decoder::new(fs::File::open(path).unwrap()).unwrap();
    assert_eq!(
        decoder.get_tag_ascii_string(Tag::GdalNodata).unwrap(),
        "-9999"
    );
    assert_eq!(
        decoder.get_tag_f64_vec(Tag::ModelPixelScaleTag).unwrap(),
        [0.5, 0.5, 0.]
    );
    assert_eq!(
        decoder.get_tag_f64_vec(Tag::ModelTiepointTag).unwrap(),
        [0., 0., 0., 100., 20., 0.]
    );
    assert_eq!(
        decoder
            .get_tag_u16_vec(Tag::GeoKeyDirectoryTag)
            .unwrap()
            .last(),
        Some(&4326)
    );
    decoder.read_image().unwrap()
}
fn plan(stack: PathBuf) -> Project {
    let mut plan = Project::default();
    plan.prediction_stacks.insert("current".into(), vec![stack]);
    plan
}
fn project_batch(src: &Path, plan: &Project, dst: &Path) -> PathBuf {
    project::project_batch(src, plan, dst, &Progress::default()).unwrap();
    dst.join("jobs/J001/current")
}
#[test]
fn export_is_opt_in_and_never_replaces_the_original_table_grid_or_map_index() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut p = model(root, "binary");
    let layer_path = root.join("a.tif");
    layer(&layer_path, &[0., 10., 90., NA]);
    p.scenarios.insert("future".into(), vec![layer_path]);
    p.binary_metrics = vec!["TSS".into()];
    p.filter_metrics = vec!["TSS".into()];
    let old = root.join("old");
    let new = root.join("new");
    project::execute(&p, &old).unwrap();
    assert!(!old.join("current/scaled").exists() && !old.join("future/scaled").exists());
    p.projection_on_0_1000 = true;
    project::execute(&p, &new).unwrap();
    for file in [
        "current/predictions.csv",
        "future/probability.tif",
        "future/binary.tif",
        "future/filtered.tif",
        "future/layers.json",
        "models.json",
        "samples.csv",
        "projection/thresholds.json",
    ] {
        assert_eq!(
            fs::read(old.join(file)).unwrap(),
            fs::read(new.join(file)).unwrap(),
            "{file}"
        );
    }
    let scenes = read(new.join("projection/index.json"))["scenarios"].clone();
    for scene in scenes.as_array().unwrap() {
        assert_eq!(scene["scaled"]["manifest"], "scaled/manifest.json");
    }
    assert_eq!(scenes[1]["primary"], "probability.tif");
    let csv = fs::read_to_string(new.join("current/scaled/predictions.csv")).unwrap();
    assert_eq!(csv.lines().next(), Some("row,CTA,ensemble"));
    let dest = new.join("future/scaled");
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 3);
    assert!(dest.join("CTA.tif").is_file() && dest.join("probability.tif").is_file());
    assert_eq!(read(dest.join("manifest.json"))["storage"], "Int16");
    let atlas = Atlas::scan(&new).unwrap();
    assert!(atlas
        .entries
        .iter()
        .any(|e| e.path == new.join("future/probability.tif")));
    assert!(atlas.entries.iter().all(|e| !e.path.starts_with(&dest)));
    assert_eq!(
        atlas.entries.len(),
        Atlas::scan(&old).unwrap().entries.len()
    );
}
#[test]
fn archived_table_rounds_only_final_scores_and_preserves_blank_rows_and_half_ties() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut p = model(root, "binary");
    p.models = vec!["GLM".into(), "CTA".into()];
    let src = root.join("src");
    project::execute(&p, &src).unwrap();
    let stack = root.join("scores.csv");
    fs::write(
        &stack,
        "GLM,CTA\n0.0005,0.0025\n0.1,0.0005\n,0.9995\nNA,NA\n0,1\n",
    )
    .unwrap();
    let mut settings = plan(stack);
    settings.ensemble_na_rm = true;
    settings.binary_metrics = vec!["TSS".into()];
    let old = project_batch(&src, &settings, &root.join("old"));
    settings.projection_on_0_1000 = true;
    let dir = project_batch(&src, &settings, &root.join("new"));
    assert_eq!(
        fs::read(old.join("predictions.csv")).unwrap(),
        fs::read(dir.join("predictions.csv")).unwrap()
    );
    let scaled = dir.join("scaled");
    let csv = fs::read_to_string(scaled.join("predictions.csv")).unwrap();
    assert_eq!(
        csv,
        "row,GLM,CTA,ensemble\n2,0,2,2\n3,100,0,50\n4,,1000,1000\n5,,,\n6,0,1000,500\n"
    );
    let manifest = read(scaled.join("manifest.json"));
    assert_eq!(manifest["missing"], 4);
    assert_eq!(manifest["valid"], 11);
    assert_eq!(manifest["rounding"], "ties_even");
    assert_eq!(
        read(root.join("new/projection.json"))["projection_on_0_1000"],
        true
    );
}
#[test]
fn scaled_raster_is_signed_with_georeference_and_missing_cells_and_does_not_feed_changes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let src = root.join("src");
    project::execute(&model(root, "relative"), &src).unwrap();
    let first = root.join("CTA.tif");
    let second = root.join("later/CTA.tif");
    fs::create_dir(root.join("later")).unwrap();
    layer(&first, &[0., 0.0625, 0.3125, NA, 1., 0.00005]);
    layer(&second, &[0., 0.0625, 0.3125, 0.5, NA, 0.00004]);
    let mut settings = plan(first);
    settings
        .prediction_stacks
        .insert("later".into(), vec![second]);
    settings.range_pairs = vec![["current".into(), "later".into()]];
    let old = project_batch(&src, &settings, &root.join("old"));
    settings.projection_on_0_1000 = true;
    let dir = project_batch(&src, &settings, &root.join("new"));
    assert_eq!(
        fs::read(old.join("prediction.tif")).unwrap(),
        fs::read(dir.join("prediction.tif")).unwrap()
    );
    let ranges = |file: &str| read(root.join(file).join("projection/index.json"))["ranges"].clone();
    assert!(ranges("new").as_array().is_some_and(|v| !v.is_empty()));
    assert_eq!(ranges("new"), ranges("old"));
    let out = dir.join("scaled");
    for file in ["CTA.tif", "prediction.tif"] {
        let DecodingResult::I16(v) = pixels(&out.join(file)) else {
            panic!("expected Int16")
        };
        assert_eq!(v, [0, 63, 313, -9999, 1000, 0]);
    }
    let manifest = read(out.join("manifest.json"));
    assert_eq!(manifest["rounding"], "half_away_from_zero");
    assert_eq!(manifest["missing"], 2);
    assert_eq!(manifest["valid"], 10);
}
#[test]
fn count_table_follows_r_decimal_ties_single_forecast_and_archive_plan_can_disable_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut p = model(root, "count");
    p.projection_digits = Some(2);
    let src = root.join("src");
    project::execute(&p, &src).unwrap();
    let forecast = root.join("forecast");
    project::forecast(&src, &[p.observations], &forecast, &Progress::default()).unwrap();
    assert_eq!(
        fs::read(src.join("current/scaled/predictions.csv")).unwrap(),
        fs::read(forecast.join("current/scaled/predictions.csv")).unwrap()
    );
    let scores = root.join("scores.csv");
    fs::write(&scores, "CTA\n0.125\n0.375\n1.005\n2.675\n10.4951\n").unwrap();
    let mut settings = plan(scores);
    let old = project_batch(&src, &settings, &root.join("old"));
    assert!(!old.join("scaled").exists());
    settings.projection_digits = Some(2);
    let dir = project_batch(&src, &settings, &root.join("new"));
    let csv = fs::read_to_string(dir.join("scaled/predictions.csv")).unwrap();
    assert_eq!(
        csv,
        "row,CTA,ensemble\n2,0.12,0.12\n3,0.38,0.38\n4,1,1\n5,2.67,2.67\n6,10.5,10.5\n"
    );
    assert_eq!(
        fs::read(old.join("predictions.csv")).unwrap(),
        fs::read(dir.join("predictions.csv")).unwrap()
    );
}
#[test]
fn abundance_grid_rounds_to_zero_digits_and_ignores_the_nodata_sentinel() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let src = root.join("src");
    project::execute(&model(root, "abundance"), &src).unwrap();
    let path = root.join("CTA.tif");
    layer(&path, &[NA, 0., 0.5, 1.5, 2.5, 1.25, 65536.5]);
    let mut settings = plan(path);
    settings.projection_digits = Some(0);
    let dir = project_batch(&src, &settings, &root.join("new"));
    let DecodingResult::F32(v) = pixels(&dir.join("scaled/prediction.tif")) else {
        panic!("expected Float32")
    };
    assert_eq!(v, [NA, 0., 1., 2., 3., 1., 65537.]);
    assert_eq!(read(dir.join("scaled/manifest.json"))["storage"], "Float32");
}
#[test]
fn incompatible_options_fail_before_publishing_and_archive_validates_the_actual_response() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bad = root.join("bad");
    for (response, scale, digits) in [
        ("count", true, None),
        ("binary", false, Some(2)),
        ("relative", true, Some(2)),
        ("abundance", false, Some(10)),
        ("ordinal", true, None),
        ("multiclass", false, Some(2)),
    ] {
        let mut p = model(root, response);
        p.projection_digits = digits;
        p.projection_on_0_1000 = scale;
        let err = project::execute(&p, &bad).unwrap_err().to_string();
        assert!(
            err.contains("SDMFLOW_PROJECTION_SCALE"),
            "{response}: {err}"
        );
        assert!(!bad.exists());
    }
    let src = root.join("src");
    let p = model(root, "binary");
    project::execute(&p, &src).unwrap();
    let settings = Project {
        response: "count".into(),
        projection_digits: Some(2),
        layers: vec![p.observations],
        ..Project::default()
    };
    let error = project::project_batch(&src, &settings, &bad, &Progress::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("SDMFLOW_PROJECTION_SCALE"), "{error}");
    assert!(!bad.exists());
}

#[test]
fn raster_member_ties_round_up_but_multi_member_ensemble_ties_go_to_even() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut p = model(root, "binary");
    p.models = vec!["GLM".into(), "CTA".into()];
    let src = root.join("src");
    project::execute(&p, &src).unwrap();
    let a = root.join("GLM.tif");
    let b = root.join("CTA.tif");
    layer(&a, &[0.0625, 0.3125, NA, 0.05]);
    layer(&b, &[0.0625, 0.3125, 0.0625, 0.075]);
    let mut settings = plan(a);
    settings
        .prediction_stacks
        .get_mut("current")
        .unwrap()
        .push(b);
    settings.ensemble_na_rm = true;
    settings.projection_on_0_1000 = true;
    let out = project_batch(&src, &settings, &root.join("new")).join("scaled");
    let DecodingResult::I16(members) = pixels(&out.join("GLM.tif")) else {
        panic!("expected Int16")
    };
    let DecodingResult::I16(primary) = pixels(&out.join("probability.tif")) else {
        panic!("expected Int16")
    };
    assert_eq!(members, [63, 313, -9999, 50]);
    assert_eq!(primary, [62, 312, 62, 62]);
    assert_eq!(
        read(out.join("manifest.json"))["primary_rounding"],
        "ties_even"
    );
}

fn compare_layers(
    root: &Path,
    base: &[f32],
    after: &[f32],
    basis: &str,
) -> Result<PathBuf, String> {
    let first = root.join("first.tif");
    let last = root.join("last.tif");
    layer(&first, base);
    layer(&last, after);
    let config: Project = serde_json::from_value(
        json!({"layers":[first,last],"biomod":{"tool":"range","basis":basis}}),
    )
    .unwrap();
    let dest = root.join("ranges");
    project::biomod::run(&config, &dest, &Progress::default()).map_err(|e| e.to_string())?;
    Ok(dest.join("R001/difference.tif"))
}
fn rejects_ordinal_delta(x: f32, z: f32) {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let err = compare_layers(root, &[0., x], &[1., z], "ordinal").unwrap_err();
    assert!(err.contains("SDMFLOW_RANGE_PRECISION"), "{err}");
    assert!(!root.join("ranges").exists());
    assert_eq!(
        fs::read_dir(root).unwrap().count(),
        2,
        "temporary output was not cleaned"
    );
}
#[test]
fn ordinal_difference_rejects_a_valid_value_which_collides_with_nodata() {
    rejects_ordinal_delta(9999., 0.);
}
#[test]
fn ordinal_difference_rejects_inexact_float32_in_both_directions() {
    // The source values are representable, but +/- 16777217 is not.
    rejects_ordinal_delta(1., 16_777_218.);
    rejects_ordinal_delta(16_777_218., 1.);
}
#[test]
fn ordinal_difference_accepts_exact_integers_and_ignores_unpaired_cells() {
    let d = tempfile::tempdir().unwrap();
    let file = compare_layers(
        d.path(),
        &[0., 63., NA, 9999., 16_777_218., 0.],
        &[63., 0., 17., NA, 2., 9999.],
        "ordinal",
    )
    .unwrap();
    let DecodingResult::F32(values) = pixels(&file) else {
        panic!("expected Float32")
    };
    assert_eq!(values, [63., -63., NA, NA, -16_777_216., 9999.]);
}
#[test]
fn ordinal_difference_guard_does_not_restrict_normalized_numeric_output() {
    let d = tempfile::tempdir().unwrap();
    let file = compare_layers(d.path(), &[9999., 1.], &[0., 16_777_218.], "numeric").unwrap();
    let DecodingResult::F32(values) = pixels(&file) else {
        panic!("expected Float32")
    };
    assert_eq!(
        values,
        [
            (-9999_f64 / 16_777_218.) as f32,
            (16_777_217_f64 / 16_777_218.) as f32
        ]
    );
}
