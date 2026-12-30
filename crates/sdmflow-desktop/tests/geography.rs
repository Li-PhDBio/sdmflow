use sdmflow_desktop::{
    geography::{accessible_area, spatial_range},
    project::{execute, prepare, Progress, Project},
};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};
use tiff::{
    decoder::{Decoder, DecodingResult},
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};

fn layer(path: &Path, width: u32, height: u32, west: f64, north: f64, values: &[f32]) {
    let mut encoder = TiffEncoder::new(File::create(path).unwrap()).unwrap();
    let mut image = encoder.new_image::<Gray32Float>(width, height).unwrap();
    image.rows_per_strip(1).unwrap();
    let tags = image.encoder();
    tags.write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
        .unwrap();
    tags.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., west, north, 0.][..])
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

fn project(d: &Path, w: u32, h: u32, x: f64, y: f64, observations: &str) -> Project {
    let climate = d.join("climate.tif");
    let data: Vec<_> = (0..w * h).map(|v| v as f32).collect();
    layer(&climate, w, h, x, y, &data);
    let input = d.join("发生记录.csv");
    fs::write(&input, observations).unwrap();
    Project {
        observations: input,
        layers: vec![climate],
        models: vec!["SRE".into()],
        weights: "uniform".into(),
        folds: 2,
        importance_reps: 0,
        ..Default::default()
    }
}

fn mask(d: &Path, name: &str) -> PathBuf {
    let dir = d.join(name);
    fs::create_dir(&dir).unwrap();
    dir.join("area.tif")
}

fn values(path: &Path) -> Vec<f32> {
    let mut d = Decoder::new(File::open(path).unwrap()).unwrap();
    match d.read_image().unwrap() {
        DecodingResult::F32(data) => data,
        _ => panic!("the mask must use the projection grid writer"),
    }
}

fn build(p: &Project, opts: Value, file: &Path) -> Value {
    accessible_area(p, &opts, file, &Progress::default()).unwrap()
}

#[test]
fn dateline_polygon_respects_holes_and_generated_files_train_without_editing_the_source() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut csv = "species,lon,lat,response,comment\n".to_string();
    for y in 0..6 {
        for x in 0..10 {
            let lon = x as f64 + 176.5;
            let lon = if lon >= 180. { lon - 360. } else { lon };
            csv.push_str(&format!(
                "sp,{lon},{},{},\" {},原始行 \"\n",
                2.5 - y as f64,
                (x + y) % 2,
                10 * y + x
            ));
        }
    }
    let mut p = project(d, 10, 6, 176., 3., &csv);
    p.response = "binary".into();
    let polygon = json!({"type":"Feature","geometry":{"type":"Polygon","coordinates":[
        [[177,-2],[-175,-2],[-175,2],[177,2],[177,-2]],
        [[179,-1],[-179,-1],[-179,1],[179,1],[179,-1]]
    ]},"properties":{}});
    let out = mask(d, "手绘");
    let meta = build(&p, json!({"method":"polygon","geojson":polygon}), &out);
    assert_eq!(meta["included_cells"], 28);
    assert_eq!(meta["accepted_rows"], 28);
    assert_eq!(meta["excluded_rows"], 32);
    assert_eq!(meta["files"]["mask"], "area.tif");
    assert!(meta["area_km2"].as_f64().unwrap() > 0.);
    let cells = values(&out);
    assert_eq!(cells.iter().filter(|&&x| x == 1.).count(), 28);
    for y in 2..4 {
        for x in 3..5 {
            assert_eq!(cells[y * 10 + x], 0.);
        }
    }
    let accepted = out.with_file_name("accepted.csv");
    let mut r = csv::Reader::from_path(&accepted).unwrap();
    assert_eq!(
        r.headers().unwrap().iter().collect::<Vec<_>>(),
        ["species", "lon", "lat", "response", "comment"]
    );
    assert_eq!(&r.records().next().unwrap().unwrap()[4], " 11,原始行 ");
    assert_eq!(fs::read_to_string(&p.observations).unwrap(), csv);
    p.observations = accepted;
    p.mask = Some(out);
    let pre = prepare(&p, &d.join("prepared"), &Progress::default()).unwrap();
    assert!(pre.validation_ready);
    assert_eq!(pre.records, 28);
    execute(&p, &d.join("trained")).unwrap();
    let pred = values(&d.join("trained/current/probability.tif"));
    assert_eq!(pred.iter().filter(|&&v| v != -9999.).count(), 28);
}

#[test]
fn grouping_avoids_bridging_separate_occurrence_clusters() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut csv = "species,lon,lat,site\n".to_string();
    for (site, start) in [("A", 1.5), ("B", 8.5)] {
        for x in [start, start + 2.] {
            for y in [0.5, 2.5] {
                csv.push_str(&format!("sp,{x},{y},{site}\n"));
            }
        }
    }
    let p = project(d, 12, 4, 0., 4., &csv);
    let single = build(&p, json!({"method":"mcp"}), &mask(d, "all"));
    let separate = build(
        &p,
        json!({"method":"mcp","group_by":"site"}),
        &mask(d, "split"),
    );
    let selected = build(
        &p,
        json!({"method":"mcp","group_by":"site","groups":["A"]}),
        &mask(d, "selected"),
    );
    assert_eq!(single["included_cells"], 30);
    assert_eq!(separate["included_cells"], 18);
    assert_eq!(selected["included_cells"], 9);
    assert_eq!(selected["accepted_rows"], 4);
    let larger = build(
        &p,
        json!({"method":"bmcp","group_by":"site","groups":["A"],"buffer_km":112.}),
        &mask(d, "wide"),
    );
    assert!(larger["included_cells"].as_u64().unwrap() > 9);
}

#[test]
fn spherical_buffer_crosses_the_dateline_and_intersects_input_mask_and_nodata() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut p = project(d, 4, 4, 178., 2., "species,lon,lat\nsp,179.5,0.5\n");
    let cfg = json!({"method":"buffer","buffer_km":112.});
    let first = mask(d, "full");
    let a = build(&p, cfg.clone(), &first);
    assert_eq!(a["included_cells"], 5);
    let cells = values(&first);
    assert_eq!(cells[6], 1.);
    assert_eq!(cells[0], 0.);
    let mut existing = [1.; 16];
    existing[4] = 0.;
    let base = d.join("old.tif");
    layer(&base, 4, 4, 178., 2., &existing);
    p.mask = Some(base);
    let mut data = [1.; 16];
    data[9] = -9999.;
    layer(&p.layers[0], 4, 4, 178., 2., &data);
    let second = mask(d, "limited");
    let b = build(&p, cfg, &second);
    assert_eq!(b["included_cells"], 3);
    assert_eq!(values(&second)[9], -9999.);
    assert_ne!(values(&second)[4], 1.);
}

#[test]
fn invalid_or_empty_geometries_cannot_publish_partial_outputs() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let p = project(
        d,
        4,
        4,
        10.,
        4.,
        "species,lon,lat\nsp,10.5,1.5\nsp,11.5,1.5\nsp,12.5,1.5\n",
    );
    let bad = [
        (json!({"method":"mcp"}), "DEGENERATE"),
        (json!({"method":"buffer","buffer_km":0}), "BUFFER"),
        (json!({"method":"bbox","bounds":[120,30,125,40]}), "EMPTY"),
        (
            json!({"method":"polygon","geojson":{"type":"Polygon","coordinates":[[[10,0],[13,3],[13,0],[10,3],[10,0]]]}}),
            "POLYGON",
        ),
        (
            json!({"method":"polygon","geojson":{"type":"Polygon","coordinates":[[[10,0],[14,0],[14,4],[10,4],[10,0]],[[16,0],[18,0],[18,2],[16,0]]]}}),
            "POLYGON",
        ),
        (
            json!({"method":"polygon","geojson":{"type":"Polygon","coordinates":[vec![[10,2];10001]]}}),
            "LIMIT",
        ),
    ];
    for (i, (cfg, code)) in bad.iter().enumerate() {
        let file = mask(d, &format!("bad{i}"));
        let msg = accessible_area(&p, cfg, &file, &Progress::default())
            .unwrap_err()
            .to_string();
        assert!(msg.contains(code), "{i} {msg}");
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 0);
    }
    let file = mask(d, "protect");
    let cfg = json!({"method":"bbox","bounds":[10.,0.,14.,4.]});
    let protected = file.with_file_name("accepted.csv");
    fs::write(&protected, b"original").unwrap();
    assert!(accessible_area(&p, &cfg, &file, &Progress::default()).is_err());
    assert_eq!(fs::read(&protected).unwrap(), b"original");
    assert!(!file.exists());
}

#[test]
fn range_rejects_unlocated_data_and_never_invents_a_default_distance() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut p = project(d, 10, 10, 0., 10., "species,response\nsp,1\nsp,0\n");
    let progress = Progress::default();
    assert!(spatial_range(&p, &json!({"source":"response"}), &progress).is_err());
    assert!(spatial_range(&p, &json!({"sample_size":1000000}), &progress).is_err());
    layer(&p.layers[0], 10, 10, 0., 10., &[5.; 100]);
    let report = spatial_range(&p, &json!({}), &progress).unwrap();
    assert!(report["suggested_block_km"].is_null());
    assert_eq!(report["ranges"][0]["reason"], "constant");
    assert_eq!(report["ranges"][0]["sample_size"], 100);
    p.categorical = vec!["climate".into()];
    assert!(spatial_range(&p, &json!({}), &progress).is_err());
    fs::write(
        &p.observations,
        "lon,lat,residual\n179,0,0.1\n-179,0,-0.2\n179,1,0.3\n",
    )
    .unwrap();
    let tiny = spatial_range(&p, &json!({"source":"residual"}), &progress).unwrap();
    assert_eq!(tiny["ranges"][0]["reason"], "insufficient_samples");
    assert!(tiny["suggested_block_km"].is_null());
}

#[test]
fn empirical_variogram_is_reproducible_and_uses_spherical_pairs() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let p = project(d, 32, 32, 165., 16., "species,lon,lat\nsp,179.5,0.5\n");
    let climate: Vec<_> = (0..1024)
        .map(|i| {
            let cell = (i / 128) * 8 + (i % 32) / 4;
            ((cell * 17431 + 777) as f64).sin() as f32
        })
        .collect();
    layer(&p.layers[0], 32, 32, 165., 16., &climate);
    let cfg = json!({"source":"environment","sample_size":1024,"bins":16,"max_lag_km":1600.});
    let a = spatial_range(&p, &cfg, &Progress::default()).unwrap();
    let b = spatial_range(&p, &cfg, &Progress::default()).unwrap();
    assert_eq!(a, b);
    let row = &a["ranges"][0];
    assert_eq!(row["sample_size"], 1024);
    assert!(row["pairs"].as_u64().unwrap() > 10000);
    let bins = row["bins"].as_array().unwrap();
    let total: u64 = bins.iter().map(|x| x["pairs"].as_u64().unwrap()).sum();
    assert_eq!(total, row["pairs"].as_u64().unwrap());
    let range = a["suggested_block_km"]
        .as_f64()
        .unwrap_or_else(|| panic!("{a}"));
    assert!((100.0..1600.).contains(&range));
}

#[test]
fn landscape_preserves_the_target_extent_and_true_positive_coordinates() {
    use sdmflow_desktop::geography::landscape;
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut p = project(
        d,
        4,
        2,
        178.,
        1.,
        "species,lon,lat,response\nsp,178.25,0.7,1\nsp,179.5,0.5,0\nsp,-179.2,-0.6,1\n",
    );
    p.response = "binary".into();
    let category = d.join("soil.tif");
    layer(&category, 4, 2, 178., 1., &[1.; 8]);
    layer(
        &p.layers[0],
        4,
        2,
        178.,
        1.,
        &[1., 2., 3., 4., -9999., 6., 7., 8.],
    );
    p.layers.insert(0, category);
    p.categorical = vec!["soil".into()];
    let a = landscape(&p, 8, 4, &Progress::default()).unwrap();
    assert_eq!(a.pixels.len(), 32);
    assert_eq!(a.meta["width"], 8);
    assert_eq!(a.meta["height"], 4);
    assert_eq!(a.meta["west"], 178.);
    assert_eq!(a.meta["east"], 182.);
    assert_eq!(a.meta["south"], -1.);
    assert_eq!(a.meta["north"], 1.);
    assert_eq!(a.meta["variable"], "climate");
    assert_eq!(a.meta["count"], 2);
    assert_eq!(a.meta["points"], json!([[178.25, 0.7], [-179.2, -0.6]]));
    assert_eq!(a.pixels[0], a.pixels[1]);
    assert_eq!(a.pixels[0], a.pixels[8]);
    assert_ne!(a.pixels[0], a.pixels[31]);
    assert_eq!(a.pixels[16], 0xe1e5e6);
    assert_ne!(a.pixels[0], a.pixels[16]);
    assert!(a.pixels.iter().all(|&v| v <= 0xffffff));
}

#[test]
fn landscape_limits_render_size_and_sampled_markers() {
    use sdmflow_desktop::geography::landscape;
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut input = String::from("species,lon,lat\n");
    for i in 0..5005 {
        input.push_str(&format!("sp,{},0.5\n", 10. + i as f64 / 10000.));
    }
    let p = project(d, 2, 1, 10., 1., &input);
    for (w, h) in [
        (0, 1),
        (1, 0),
        (4097, 1),
        (2000, 2000),
        (usize::MAX, usize::MAX),
    ] {
        assert!(landscape(&p, w, h, &Progress::default()).is_err());
    }
    let ready = Progress::default();
    let first = landscape(&p, 2, 1, &ready).unwrap();
    let second = landscape(&p, 4, 2, &ready).unwrap();
    assert_eq!(first.meta["count"], 5005);
    assert_eq!(first.meta["points"].as_array().unwrap().len(), 5000);
    assert_eq!(first.meta["points"], second.meta["points"]);
    let stopped = Progress::default();
    stopped.cancel();
    assert!(landscape(&p, 2, 1, &stopped).is_err());
}

#[test]
fn hand_drawn_longitudes_can_follow_an_unwrapped_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let p = project(d, 4, 2, 178., 1., "species,lon,lat\nsp,-179.5,0.5\n");
    let direct = mask(d, "continuous");
    let wrapped = mask(d, "wrapped");
    let shape = mask(d, "polygon");
    build(
        &p,
        json!({"method":"bbox","bounds":[179.,-1.,181.,1.]}),
        &direct,
    );
    build(
        &p,
        json!({"method":"bbox","bounds":[179.,-1.,-179.,1.]}),
        &wrapped,
    );
    build(
        &p,
        json!({"method":"polygon","geojson":{"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":{"type":"MultiPolygon","coordinates":[[[[179,-1],[181,-1],[181,1],[179,1],[179,-1]]]]}}
        ]}}),
        &shape,
    );
    assert_eq!(values(&direct), [0., 1., 1., 0., 0., 1., 1., 0.]);
    assert_eq!(values(&direct), values(&wrapped));
    assert_eq!(values(&shape), values(&wrapped));
    let outline: Value =
        serde_json::from_slice(&fs::read(shape.with_file_name("area.geojson")).unwrap()).unwrap();
    assert_eq!(outline["features"].as_array().unwrap().len(), 2);
}
