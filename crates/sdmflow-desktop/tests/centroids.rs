use sdmflow_desktop::{
    example,
    project::{self, Progress, Project},
};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use tiff::{
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};

const R: f64 = 6371.0088;
const NA: f32 = -9999.;

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn close(value: &Value, target: f64) {
    let number = value.as_f64().unwrap();
    assert!((number - target).abs() < 1e-8, "{number} expected {target}");
}

fn model(root: &Path, ordinal: bool) {
    let csv = root.join("observations.csv");
    let mut data = String::from("species,response,fold,a,b\n");
    for i in 0..180 {
        let y = if ordinal { i / 60 } else { i / 90 };
        data.push_str(&format!("sp,{y},{},{},{}\n", 1 + i % 5, i, i * 7 % 23));
    }
    fs::write(&csv, data).unwrap();
    let p=serde_json::from_value(json!({
        "response":if ordinal {"ordinal"}else{"binary"},"ensemble":if ordinal {"EMmode"}else{"EMmean"},
        "observations":csv,"table_columns":["a","b"],"cv":"user","models":["CTA"],
        "weights":"uniform","importance_reps":0
    })).unwrap();
    project::execute(&p, &root.join("models")).unwrap();
}

fn layer(root: &Path, p: &mut Project, name: &str, width: u32, grid: [f64; 4], values: &[f32]) {
    let [x, y, dx, dy] = grid;
    let dir = root.join(name);
    fs::create_dir(&dir).unwrap();
    let path = dir.join("CTA.tif");
    let mut encoder = TiffEncoder::new(fs::File::create(&path).unwrap()).unwrap();
    let height = values.len() as u32 / width;
    let mut image = encoder.new_image::<Gray32Float>(width, height).unwrap();
    let meta = image.encoder();
    meta.write_tag(Tag::ModelPixelScaleTag, &[dx, dy, 0.][..])
        .unwrap();
    meta.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., x, y, 0.][..])
        .unwrap();
    meta.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )
    .unwrap();
    meta.write_tag(Tag::GdalNodata, "-9999").unwrap();
    image.write_data(values).unwrap();
    p.prediction_stacks.insert(name.into(), vec![path]);
}

fn compare(root: &Path, p: &mut Project, pairs: &[(&str, &str)]) -> Value {
    p.range_pairs = pairs.iter().map(|&(a, b)| [a.into(), b.into()]).collect();
    let out = root.join("result");
    project::project_batch(&root.join("models"), p, &out, &Progress::default()).unwrap();
    let index = read(&out.join("projection/index.json"));
    let mut table = csv::Reader::from_path(out.join("projection/centroids.csv")).unwrap();
    assert!(table.headers().unwrap().iter().any(|n| n == "distance_km"));
    let records = table.records().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(records.len(), index["ranges"].as_array().unwrap().len());
    index
}

fn change<'a>(index: &'a Value, a: &str, b: &str) -> &'a Value {
    index["ranges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["from"] == a
                && r["to"] == b
                && r["target"] == "ensemble"
                && matches!(r["metric"].as_str(), Some("default" | "ordinal"))
        })
        .unwrap()
}

#[test]
fn dateline_centroids_use_only_the_intersection_and_reverse_their_bearing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    model(root, false);
    let mut p = Project::default();
    let grid = [178., 0.5, 1., 1.];
    layer(root, &mut p, "west", 4, grid, &[1., 1., 0., NA]);
    layer(root, &mut p, "east", 4, grid, &[NA, 0., 1., 1.]);
    layer(root, &mut p, "middle", 4, grid, &[0., 1., 1., 0.]);
    p.binary_metrics = vec!["TSS".into()];
    let result = compare(
        root,
        &mut p,
        &[("west", "east"), ("east", "west"), ("middle", "west")],
    );
    let a = change(&result, "west", "east");
    assert_eq!(a["common_cells"], 2);
    assert_eq!(a["Loss"], 1.0);
    assert_eq!(a["Gain"], 1.0);
    let c = &a["centroid"];
    assert_eq!(c["status"], "ok");
    assert_eq!(c["common_cells"], 2);
    assert_eq!(c["from_cells"], 1);
    assert_eq!(c["to_cells"], 1);
    close(&c["from_lon"], 179.5);
    close(&c["to_lon"], -179.5);
    close(&c["distance_km"], R * 1_f64.to_radians());
    close(&c["bearing_deg"], 90.);
    let back = &change(&result, "east", "west")["centroid"];
    close(&back["distance_km"], R * 1_f64.to_radians());
    close(&back["bearing_deg"], 270.);
    let mid = &change(&result, "middle", "west")["centroid"];
    close(&mid["from_lon"], -180.);
    for r in result["ranges"].as_array().unwrap() {
        assert!(r["centroid"].is_object());
    }
}

#[test]
fn latitude_weighting_uses_spherical_area_and_mean_vectors() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    model(root, false);
    let mut p = Project::default();
    let grid = [10., 90., 1., 60.];
    layer(root, &mut p, "north", 1, grid, &[1., 1.]);
    layer(root, &mut p, "equator", 1, grid, &[0., 1.]);
    let index = compare(root, &mut p, &[("north", "equator")]);
    let row = change(&index, "north", "equator");
    let c = &row["centroid"];
    let latitude = (3_f64.sqrt() / 5.).atan();
    close(&c["from_lat"], latitude.to_degrees());
    close(&c["from_lon"], 10.5);
    close(&c["distance_km"], R * latitude);
    close(&c["bearing_deg"], 180.);
    close(&c["from_km2"], R.powi(2) * 1_f64.to_radians() * 1.5);
    close(&c["to_km2"], R.powi(2) * 1_f64.to_radians());
}

#[test]
fn missing_areas_and_opposing_vectors_are_not_reported_as_zero_kilometres() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    model(root, false);
    let mut p = Project::default();
    let grid = [-180., 0.5, 90., 1.];
    for (key, data) in [
        ("none", [0.; 4]),
        ("none2", [0.; 4]),
        ("point", [1., 0., 0., 0.]),
        ("opposite", [0., 0., 1., 0.]),
        ("both", [1., 0., 1., 0.]),
        ("a", [1., NA, NA, NA]),
        ("b", [NA, 1., NA, NA]),
    ] {
        layer(root, &mut p, key, 4, grid, &data);
    }
    layer(
        root,
        &mut p,
        "shift",
        4,
        [-179., 0.5, 90., 1.],
        &[1., 0., 0., 0.],
    );
    let index = compare(
        root,
        &mut p,
        &[
            ("none", "point"),
            ("point", "none"),
            ("none", "none2"),
            ("point", "opposite"),
            ("both", "point"),
            ("a", "b"),
            ("point", "shift"),
        ],
    );
    for (a, b, status) in [
        ("none", "point", "empty_from"),
        ("point", "none", "empty_to"),
        ("none", "none2", "empty_both"),
        ("both", "point", "cancelled_from"),
        ("a", "b", "no_common_cells"),
        ("point", "shift", "different_grid"),
    ] {
        let c = &change(&index, a, b)["centroid"];
        assert_eq!(c["status"], status);
        assert!(c["distance_km"].is_null() && c["bearing_deg"].is_null());
    }
    let c = &change(&index, "point", "opposite")["centroid"];
    close(&c["distance_km"], std::f64::consts::PI * R);
    assert_eq!(c["bearing_status"], "antipodal");
    assert!(c["bearing_deg"].is_null());
}

#[test]
fn ordinal_centroids_ignore_nonzero_grade_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    model(root, true);
    let mut p = Project::default();
    let grid = [10., 0.5, 1., 1.];
    layer(root, &mut p, "low", 4, grid, &[0., 1., 1., 0.]);
    layer(root, &mut p, "high", 4, grid, &[0., 2., 1., 0.]);
    let index = compare(root, &mut p, &[("low", "high")]);
    let row = change(&index, "low", "high");
    assert_eq!(row["Gain"], 1.);
    let c = &row["centroid"];
    assert_eq!(c["basis"], "nonzero_occupancy");
    close(&c["from_lon"], 12.);
    close(&c["distance_km"], 0.);
    assert_eq!(c["bearing_status"], "coincident");
    assert!(c["bearing_deg"].is_null());
}

#[test]
fn cold_fir_automatic_pairs_synchronize_with_legacy_range_and_registered_outputs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let data = root.join("sample");
    example::export(&data).unwrap();
    let mut p = Project::load(&data.join("project.json")).unwrap();
    p.scenarios
        .insert("control".into(), p.layers.iter().cloned().rev().collect());
    let out = root.join("out");
    project::execute(&p, &out).unwrap();
    let index = read(&out.join("projection/index.json"));
    let row = change(&index, "current", "control");
    assert_eq!(row["common_cells"], 5176);
    let c = &row["centroid"];
    assert_eq!(c["status"], "ok");
    assert!(c["from_cells"].as_u64().unwrap() > 0);
    close(&c["distance_km"], 0.);
    assert!(c["bearing_deg"].is_null());
    let detail = out
        .join("projection")
        .join(row["folder"].as_str().unwrap())
        .join("range.json");
    assert_eq!(&read(&detail)["centroid"], c);
    assert_eq!(&read(&out.join("control/range.json"))["centroid"], c);
    assert!(read(&out.join("artifacts.json"))["projection/centroids.csv"].is_string());
    assert!(fs::read_to_string(out.join("projection/index.html"))
        .unwrap()
        .contains("centroids.csv"));
}
