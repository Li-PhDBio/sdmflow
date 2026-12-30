use sdmflow_desktop::atlas::{Atlas, Kind, Viewport};
use std::{
    fs::{self, File},
    path::Path,
};
use tiff::{
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};
fn write_values(p: &Path, v: &[f32]) {
    let mut enc = TiffEncoder::new(File::create(p).unwrap()).unwrap();
    let mut image = enc.new_image::<Gray32Float>(6, 4).unwrap();
    image.rows_per_strip(2).unwrap();
    let d = image.encoder();
    d.write_tag(Tag::ModelPixelScaleTag, &[0.5, 0.5, 0.][..])
        .unwrap();
    d.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 100., 30., 0.][..])
        .unwrap();
    d.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )
    .unwrap();
    d.write_tag(Tag::GdalNodata, "-9999").unwrap();
    image.write_data(v).unwrap();
}
fn raster(p: &Path) {
    let v = (0..24)
        .map(|i| if i == 17 { -9999. } else { i as f32 })
        .collect::<Vec<_>>();
    write_values(p, &v);
}
#[test]
fn change_maps_resolve_their_basis_without_reclassifying_grade_differences() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let change = root.join("change.tif");
    write_values(&change, &[1.; 24]);
    write_values(&root.join("difference.tif"), &[2.; 24]);
    fs::write(
        root.join("layers.json"),
        br#"{"outputs":["change","difference"]}"#,
    )
    .unwrap();
    let render = || Viewport::default().read(&change, 6, 4).unwrap();
    let save = |basis: &str| {
        fs::write(
            root.join("range.json"),
            serde_json::json!({"basis": basis}).to_string(),
        )
        .unwrap();
    };
    let legacy = render();
    save("binary_occupancy");
    let binary = render();
    save("ordinal_grade");
    let ordinal = render();
    assert_ne!(ordinal.kind, binary.kind);
    assert_ne!(legacy.kind, binary.kind);
    assert!(legacy.legend().contains("依据未知"));
    assert!(legacy.kind.label(1.).is_none());
    assert!(ordinal.legend().contains("等级上升"));
    assert!(!ordinal.legend().contains("新增"));
    assert_eq!(binary.kind.label(1.), Some("新增"));
    assert_eq!(ordinal.kind.label(1.), Some("等级上升"));
    assert_eq!(ordinal.kind.label(-1.), Some("非零持平"));
    assert_eq!(ordinal.kind.label(0.5), None);
    assert_eq!(ordinal.kind.label(f64::NAN), None);
    assert_eq!(ordinal.pixels, binary.pixels);
    let atlas = Atlas::scan(root).unwrap();
    assert_eq!(atlas.entries[0].kind, ordinal.kind);
    assert_eq!(atlas.entries[1].kind, Kind::Continuous);
    save("unknown");
    assert_eq!(render().kind, legacy.kind);
    fs::write(root.join("range.json"), "not-json").unwrap();
    assert_eq!(render().kind, legacy.kind);
}

#[test]
fn native_zoom_uses_original_pixels_and_preserves_the_anchor() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("values.tif");
    raster(&p);
    let initial = Viewport::default();
    let first = initial.read(&p, 600, 400).unwrap();
    assert_eq!((first.width, first.height), (600, 400));
    let north = first.probe(0, 0).unwrap();
    assert_eq!(
        (north.lon, north.lat, north.value),
        (100.25, 29.75, Some(0.))
    );
    let south = first.probe(599, 399).unwrap();
    assert_eq!(
        (south.lon, south.lat, south.value),
        (102.75, 28.25, Some(23.))
    );
    assert_eq!(first.probe(525, 275).unwrap().value, None);
    assert!(first.probe(600, 400).is_none());
    let mut view = initial;
    view.zoom_at(2., 0.6, 0.3);
    let second = view.read(&p, 600, 400).unwrap();
    assert_eq!(first.probe(360, 120), second.probe(360, 120));
    view.pan(2., -2.);
    let last = view.read(&p, 600, 400).unwrap();
    assert_eq!(last.probe(599, 0).unwrap().value, Some(5.));
    assert!(view.read(&p, 100000, 100000).is_err());
    let fit = initial.read(&p, 420, 420).unwrap();
    assert_eq!((fit.width, fit.height), (420, 280));
}
#[test]
fn inventory_only_includes_result_layers_and_ignores_incomplete_jobs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for folder in [
        "current",
        "future",
        "ensembles/all/current",
        ".partial-X/current",
        ".sdmflow-cache",
    ] {
        fs::create_dir_all(root.join(folder)).unwrap();
        raster(&root.join(folder).join("probability.tif"));
        fs::write(
            root.join(folder).join("layers.json"),
            br#"{"outputs":["probability"]}"#,
        )
        .unwrap();
    }
    raster(&root.join("current/random.tif"));
    let atlas = Atlas::scan(root).unwrap();
    assert_eq!(atlas.entries.len(), 3);
    assert_eq!(atlas.entries[0].name, "current / probability");
    assert_eq!(atlas.entries[0].kind, Kind::Probability);
    assert!(atlas.entries.iter().all(|l| l.path.starts_with(root)));
    fs::write(
        root.join("current/layers.json"),
        br#"{"outputs":["../unsafe"]}"#,
    )
    .unwrap();
    assert!(Atlas::scan(root).is_err());
}

#[test]
fn crossing_grid_wraps_positions_and_rejects_duplicate_meridian() {
    use sdmflow_desktop::project::{prepare, Progress, Project};
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    let tif = d.join("seam.tif");
    {
        let mut enc = TiffEncoder::new(File::create(&tif).unwrap()).unwrap();
        let mut img = enc.new_image::<Gray32Float>(8, 2).unwrap();
        img.encoder()
            .write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
            .unwrap();
        img.encoder()
            .write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 176., 1., 0.][..])
            .unwrap();
        img.encoder()
            .write_tag(
                Tag::GeoKeyDirectoryTag,
                &[
                    1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
                ][..],
            )
            .unwrap();
        img.write_data(&(0..16).map(|i| i as f32).collect::<Vec<_>>())
            .unwrap();
    }
    let frame = Viewport::default().read(&tif, 80, 20).unwrap();
    assert_eq!(frame.probe(39, 0).unwrap().lon, 179.5);
    assert_eq!(frame.probe(40, 0).unwrap().lon, -179.5);
    let file = d.join("points.csv");
    let mut p = Project {
        observations: file.clone(),
        layers: vec![tif],
        response: "binary".into(),
        models: vec![],
        cv: "user".into(),
        ..Default::default()
    };
    let header = "species,longitude,latitude,response,fold\n";
    let rows = "sp,177.5,0.5,1,1\nsp,179.5,0.5,0,1\nsp,180.5,0.5,0,2\nsp,181.5,0.5,1,2\n";
    fs::write(&file, format!("{header}{rows}")).unwrap();
    let good = d.join("prepared");
    prepare(&p, &good, &Progress::default()).unwrap();
    let mut rdr = csv::Reader::from_path(good.join("samples.csv")).unwrap();
    let a = rdr.records().nth(2).unwrap().unwrap();
    assert_eq!(&a[0], "4");
    assert_eq!(&a[2], "-179.5");
    assert_eq!(&a[6], "4");
    fs::write(&file, format!("{header}sp,180,0.5,1,1\nsp,-180,0.5,0,2\n")).unwrap();
    p.deduplicate = true;
    assert!(prepare(&p, &d.join("dup"), &Progress::default())
        .unwrap_err()
        .to_string()
        .contains("同像元"));
}

#[test]
fn priority_grids_reserve_unseen_categories_in_order_and_travel_with_project() {
    use sdmflow_desktop::project::{export_portable, prepare, Progress, Project};
    use serde_json::json;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let data = root.join("sites.csv");
    let habitat = root.join("habitat.tif");
    let a = root.join("优先 一.tif");
    let b = root.join("备选.tif");
    let mut sites = String::from("species,lon,lat,response\n");
    for i in 0..6 {
        sites.push_str(&format!("test,{},29.75,1\n", 100.25 + i as f64 * 0.5));
    }
    fs::write(&data, sites).unwrap();
    write_values(
        &habitat,
        &(0..24).map(|i| (1 + i / 6) as f32).collect::<Vec<_>>(),
    );
    let mut first = [0.; 24];
    first[8] = 1.;
    first[14] = -9999.;
    let mut second = [0.; 24];
    second[10] = 1.;
    second[14] = 1.;
    second[21] = 1.;
    write_values(&a, &first);
    write_values(&b, &second);
    let config = json!({"observations":data,"layers":[habitat],"reference_sampling":true,
        "response":"presence","categorical":["habitat"],"background":3,"folds":2,
        "priority_masks":[a,b],"models":["GLM"]});
    let run = |cfg: serde_json::Value, name: &str| {
        let project: Project = serde_json::from_value(cfg).unwrap();
        let dest = root.join(name);
        prepare(&project, &dest, &Progress::default()).map(|_| dest)
    };
    let ids = |dir: &Path| {
        let mut ids = csv::Reader::from_path(dir.join("samples.csv"))
            .unwrap()
            .records()
            .map(|r| r.unwrap()[0].parse::<usize>().unwrap())
            .collect::<Vec<_>>();
        ids.sort();
        ids
    };
    let out = run(config.clone(), "out").unwrap();
    assert_eq!(ids(&out), [0, 1, 2, 3, 4, 5, 8, 14, 21]);
    let mut reverse = config.clone();
    reverse["priority_masks"] = json!([b, a]);
    assert_eq!(
        ids(&run(reverse, "reverse").unwrap()),
        [0, 1, 2, 3, 4, 5, 10, 14, 21]
    );
    let portable = root.join("portable");
    export_portable(&out, &portable, &Progress::default()).unwrap();
    let mut bad = config.clone();
    bad["priority_masks"] = json!([a, a]);
    assert!(run(bad, "same").is_err());
    first[8] = 2.;
    write_values(&a, &first);
    assert!(run(config, "invalid").is_err());
    let copy = Project::load_for_preparation(&portable.join("project.json")).unwrap();
    let rerun = root.join("rerun");
    prepare(&copy, &rerun, &Progress::default()).unwrap();
    assert_eq!(ids(&out), ids(&rerun));
}
