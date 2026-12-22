use sdmflow_desktop::atlas::{Atlas, Kind, Viewport};
use std::{
    fs::{self, File},
    path::Path,
};
use tiff::{
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};
fn raster(p: &Path) {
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
    let v = (0..24)
        .map(|i| if i == 17 { -9999. } else { i as f32 })
        .collect::<Vec<_>>();
    image.write_data(&v).unwrap();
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
