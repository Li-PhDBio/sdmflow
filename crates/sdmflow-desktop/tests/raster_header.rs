use sdmflow_desktop::{example, raster_metadata};

#[test]
fn inspect_a_predictor_without_writing_to_it() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("demo");
    example::export(&d).unwrap();
    let tif = d.join("climate/bio01.tif");
    let before = std::fs::read(&tif).unwrap();
    let header = raster_metadata(&tif).unwrap();
    assert_eq!(header["width"], 150);
    assert_eq!(header["height"], 120);
    assert_eq!(header["epsg"], 4326);
    for (name, value) in [
        ("west", 12.5),
        ("east", 15.),
        ("north", 49.),
        ("south", 47.),
        ("dx", 1. / 60.),
        ("dy", 1. / 60.),
    ] {
        assert!(
            (header[name].as_f64().unwrap() - value).abs() < 1e-7,
            "{name} {header}"
        );
    }
    assert!(header["offset"].is_number() && header["scale"].is_number());
    assert_eq!(std::fs::read(&tif).unwrap(), before);
    assert!(raster_metadata(&d.join("observations.csv")).is_err());
}
