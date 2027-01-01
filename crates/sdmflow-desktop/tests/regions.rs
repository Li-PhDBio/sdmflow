use sdmflow_desktop::regions::zonal_summary;
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    path::Path,
};
use tiff::{
    encoder::{
        colortype::{ColorType, Gray32Float, GrayI16, RGB8},
        TiffEncoder, TiffValue,
    },
    tags::Tag,
};

fn raster<C: ColorType>(
    path: &Path,
    width: u32,
    height: u32,
    x: f64,
    projected: bool,
    data: &[C::Inner],
) where
    [C::Inner]: TiffValue,
{
    let mut tiff = TiffEncoder::new(File::create(path).unwrap()).unwrap();
    let mut image = tiff.new_image::<C>(width, height).unwrap();
    image.rows_per_strip(1).unwrap();
    let d = image.encoder();
    let dx = if width > 360 { 0.01 } else { 1.0 };
    d.write_tag(Tag::ModelPixelScaleTag, &[dx, 1., 0.][..])
        .unwrap();
    d.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., x, 60., 0.][..])
        .unwrap();
    let (kind, key, epsg) = if projected {
        (1, 3072, 3857)
    } else {
        (2, 2048, 4326)
    };
    d.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, kind, 1025, 0, 1, 1, key, 0, 1, epsg,
        ][..],
    )
    .unwrap();
    d.write_tag(Tag::GdalNodata, "-9999").unwrap();
    image.write_data(data).unwrap();
}

fn layer(path: &Path, values: &[f32]) {
    raster::<Gray32Float>(path, 4, values.len() as u32 / 4, 100., false, values);
}
fn reject(layer: &Path, zones: &Path, code: &str) {
    let message = zonal_summary(layer, zones).unwrap_err().to_string();
    assert!(message.contains(code), "{code} missing in {message}");
}
fn close(cell: &Value, expected: f64) {
    let actual = cell.as_f64().unwrap();
    assert!((actual - expected).abs() < 1e-8, "{actual} vs {expected}");
}

#[test]
fn zero_is_a_region_and_area_uses_row_latitudes_on_the_shared_mask() {
    let d = tempfile::tempdir().unwrap();
    let map = d.path().join("GLM_binary_TSS.tif");
    let zones = d.path().join("用户区划.tif");
    layer(&map, &[0., 1., 1., -9999., 1., 0., -9999., 0.]);
    raster::<GrayI16>(&zones, 4, 2, 100., false, &[0, 0, -7, 0, 0, -7, 5, -9999]);
    let before = (fs::read(&map).unwrap(), fs::read(&zones).unwrap());
    let data = zonal_summary(&map, &zones).unwrap();
    assert_eq!(data["basis"], "binary");
    assert_eq!(
        data["columns"],
        json!([
            "区号",
            "有效像元",
            "有效面积（km²）",
            "不适生像元",
            "不适生面积（km²）",
            "适生像元",
            "适生面积（km²）"
        ])
    );
    assert_eq!(data["common_cells"], 5);
    let area = |north: f64| {
        6371.0088_f64.powi(2)
            * 1_f64.to_radians()
            * (north.to_radians().sin() - (north - 1.).to_radians().sin())
    };
    let (a, b) = (area(60.), area(59.));
    close(&data["area_km2"], 3. * a + 2. * b);
    let rows = data["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let ids = |row: &Value| [0, 1, 3, 5].map(|i: usize| row[i].as_i64().unwrap());
    assert_eq!(ids(&rows[0]), [-7, 2, 1, 1]);
    assert_eq!(ids(&rows[1]), [0, 3, 1, 2]);
    close(&rows[0][2], a + b);
    close(&rows[0][4], b);
    close(&rows[0][6], a);
    close(&rows[1][2], 2. * a + b);
    close(&rows[1][4], a);
    close(&rows[1][6], a + b);
    assert_eq!(before, (fs::read(&map).unwrap(), fs::read(&zones).unwrap()));
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
}

#[test]
fn changes_follow_the_range_basis_and_never_mix_occupancy_and_grades() {
    let d = tempfile::tempdir().unwrap();
    let map = d.path().join("change.tif");
    let zones = d.path().join("zones.tif");
    let meta = d.path().join("range.json");
    layer(&map, &[-2., -1., 0., 1.]);
    layer(&zones, &[4.; 4]);
    reject(&map, &zones, "SDMFLOW_REGION_BASIS");
    for (basis, labels) in [
        (
            "binary_occupancy",
            ["丧失", "持续适生", "持续不适生", "新增"],
        ),
        (
            "ordinal_grade",
            ["等级下降", "非零持平", "零持平", "等级上升"],
        ),
    ] {
        fs::write(&meta, json!({"basis":basis}).to_string()).unwrap();
        let result = zonal_summary(&map, &zones).unwrap();
        assert_eq!(result["basis"], basis);
        assert_eq!(result["common_cells"], 4);
        for (i, title) in labels.iter().enumerate() {
            let col = 3 + i * 2;
            assert_eq!(result["columns"][col], format!("{title}像元"));
            assert_eq!(result["rows"][0][col], 1);
            close(
                &result["rows"][0][col + 1],
                result["area_km2"].as_f64().unwrap() / 4.,
            );
        }
    }
    layer(&map, &[-2., -1., 0., 2.]);
    reject(&map, &zones, "SDMFLOW_REGION_CLASS");
}

#[test]
fn rejects_shifted_projected_multiband_or_noninteger_zone_sources() {
    let d = tempfile::tempdir().unwrap();
    let map = d.path().join("binary.tif");
    let zones = d.path().join("zones.tif");
    layer(&map, &[0., 1., 0., 1.]);
    raster::<GrayI16>(&zones, 4, 1, 100.1, false, &[3; 4]);
    reject(&map, &zones, "SDMFLOW_REGION_GRID");
    raster::<GrayI16>(&zones, 4, 1, 100., true, &[3; 4]);
    reject(&map, &zones, "SDMFLOW_REGION_CRS");
    raster::<RGB8>(&zones, 4, 1, 100., false, &[0; 12]);
    assert!(zonal_summary(&map, &zones).is_err());
    layer(&zones, &[0., 2., 1.5, 3.]);
    reject(&map, &zones, "SDMFLOW_REGION_ID");
    layer(&zones, &[-9999.; 4]);
    reject(&map, &zones, "SDMFLOW_REGION_NO_OVERLAP");
}

#[test]
fn probability_is_not_a_binary_product_even_if_the_sample_happens_to_be_binary() {
    let d = tempfile::tempdir().unwrap();
    let zones = d.path().join("zones.tif");
    layer(&zones, &[1., -9999., 0., 2.]);
    for name in ["probability.tif", "filtered_TSS.tif", "prediction.tif"] {
        let map = d.path().join(name);
        layer(&map, &[0., 1., 1., 0.]);
        reject(&map, &zones, "SDMFLOW_REGION_LAYER");
    }
    let map = d.path().join("binary.tif");
    layer(&map, &[0., 0.5, 1., 0.]);
    reject(&map, &zones, "SDMFLOW_REGION_CLASS");
    layer(&map, &[0., -9999., 1., 0.]);
    layer(&zones, &[1., 2.5, 0., 2.]);
    reject(&map, &zones, "SDMFLOW_REGION_ID");
}

#[test]
fn high_cardinality_zone_maps_have_a_hard_limit() {
    let d = tempfile::tempdir().unwrap();
    let map = d.path().join("binary.tif");
    let zones = d.path().join("zones.tif");
    let mut codes: Vec<i16> = (0..4097).collect();
    raster::<Gray32Float>(&map, 4097, 1, 0., false, &[1.; 4097]);
    raster::<GrayI16>(&zones, 4097, 1, 0., false, &codes);
    reject(&map, &zones, "SDMFLOW_REGION_LIMIT");
    codes[4096] = 0;
    raster::<GrayI16>(&zones, 4097, 1, 0., false, &codes);
    let result = zonal_summary(&map, &zones).unwrap();
    assert_eq!(result["rows"].as_array().unwrap().len(), 4096);
    assert_eq!(result["rows"][0][1], 2);
}

#[test]
fn numeric_range_labels_distinguish_abundance_from_suitability_and_grades() {
    let d = tempfile::tempdir().unwrap();
    let map = d.path().join("change.tif");
    let zones = d.path().join("zones.tif");
    layer(&map, &[-2., -1., 0., 1.]);
    layer(&zones, &[1., 1., 1., 1.]);
    fs::write(
        d.path().join("range.json"),
        serde_json::to_vec(&json!({"basis":"numeric_change"})).unwrap(),
    )
    .unwrap();
    let report = zonal_summary(&map, &zones).unwrap();
    assert_eq!(report["basis"], "numeric_change");
    assert_eq!(report["common_cells"], 4);
    assert_eq!(report["columns"][3], "数值下降像元");
    assert_eq!(report["columns"][9], "数值上升像元");
}

#[test]
fn standalone_transform_and_range_operate_on_geotiffs_without_refitting_models() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    layer(
        &root.join("now.tif"),
        &[0., 0.5, 1., 0., -9999., 1., 0.2, 0.8],
    );
    layer(
        &root.join("next.tif"),
        &[0., 0., 0.5, 1., 0., -9999., 0.3, 0.5],
    );
    let mut p: sdmflow_desktop::project::Project = serde_json::from_value(json!({
        "layers":[root.join("now.tif"),root.join("next.tif")],
        "biomod":{"tool":"range","basis":"binary","threshold":0.5}}))
    .unwrap();
    let progress = sdmflow_desktop::project::Progress::default();
    let result = root.join("analysis");
    sdmflow_desktop::project::biomod::run(&p, &result, &progress).unwrap();
    let m: Value =
        serde_json::from_slice(&fs::read(result.join("R001/range.json")).unwrap()).unwrap();
    assert_eq!(m["biomod2"]["Loss"], 1.);
    assert_eq!(m["biomod2"]["Gain"], 1.);
    assert_eq!(m["common_cells"], 6);
    p.biomod=Some(serde_json::from_value(json!({"tool":"statistics","settings":{"operation":"bm_BinaryTransformation","threshold":[0.5,0.7]}})).unwrap());
    let out = root.join("transform");
    sdmflow_desktop::project::biomod::run(&p, &out, &progress).unwrap();
    let decoder = |file: &str| {
        use tiff::decoder::{Decoder, DecodingResult};
        let mut image = Decoder::new(File::open(out.join(file)).unwrap()).unwrap();
        let DecodingResult::F32(v) = image.read_image().unwrap() else {
            panic!()
        };
        v
    };
    assert_eq!(
        decoder("L001/binary.tif"),
        vec![0., 1., 1., 0., -9999., 1., 0., 1.]
    );
    assert_eq!(
        decoder("L002/binary.tif"),
        vec![0., 0., 0., 1., 0., -9999., 0., 0.]
    );
}
