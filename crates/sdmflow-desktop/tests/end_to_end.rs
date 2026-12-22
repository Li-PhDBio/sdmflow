use sdmflow_desktop::run;
use std::{
    fs::{self, File},
    path::Path,
};
use tiff::{
    decoder::{Decoder, DecodingResult},
    encoder::{colortype::Gray32Float, TiffEncoder},
    tags::Tag,
};

fn layer(path: &Path, x: f64, values: &[f32]) {
    let mut e = TiffEncoder::new(File::create(path).unwrap()).unwrap();
    let mut img = e.new_image::<Gray32Float>(4, 4).unwrap();
    img.rows_per_strip(2).unwrap();
    let d = img.encoder();
    d.write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
        .unwrap();
    d.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., x, 4., 0.][..])
        .unwrap();
    d.write_tag(
        Tag::GeoKeyDirectoryTag,
        &[
            1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
        ][..],
    )
    .unwrap();
    d.write_tag(Tag::GdalNodata, "-9999").unwrap();
    img.write_data(values).unwrap();
}

#[test]
fn desktop_workflow() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let csv = p.join("分布点.csv");
    let a = p.join("bio1.tif");
    let b = p.join("bio2.tif");
    let xs = [
        0., 1., 2., 3., 0., 1., 2., 3., 0., 1., 2., 3., 0., 1., 2., -9999.,
    ];
    let ys = [
        0., 0., 0., 0., 1., 1., 1., 1., 2., 2., 2., 2., 3., 3., 3., 3.,
    ];
    layer(&a, 100., &xs);
    layer(&b, 100., &ys);
    let raw="species,longitude,latitude\nA,100.5,3.5\nA,100.5,2.5\nA,100.5,1.5\nA,101.5,3.5\nA,101.5,2.5\n";
    fs::write(&csv, raw).unwrap();
    let layers = vec![a.clone(), b.clone()];
    let out = p.join("result");
    let r = run(&csv, &layers, &out).unwrap();
    assert_eq!((r.presences, r.background), (5, 10));
    assert!(r.auc > 0.7);
    let mut d = Decoder::new(File::open(out.join("probability.tif")).unwrap()).unwrap();
    assert_eq!(d.dimensions().unwrap(), (4, 4));
    assert_eq!(d.get_tag_f64_vec(Tag::ModelTiepointTag).unwrap()[3], 100.);
    let DecodingResult::F32(v) = d.read_image().unwrap() else {
        panic!()
    };
    assert_eq!(v[15], -9999.);
    assert!(v[0] > v[3]);
    let table = fs::read_to_string(out.join("samples.csv")).unwrap();
    assert_eq!(table.lines().count(), 16);
    let j: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("model.json")).unwrap()).unwrap();
    let mut eta = j["fit"]["intercept"].as_f64().unwrap();
    for i in 0..2 {
        eta -= j["mean"][i].as_f64().unwrap() / j["sd"][i].as_f64().unwrap()
            * j["fit"]["coefficients"][i].as_f64().unwrap();
    }
    assert!((1. / (1. + (-eta).exp()) - v[0] as f64).abs() < 1e-6);
    assert!(run(&csv, &layers, &out).is_err());
    assert_eq!(fs::read_to_string(&csv).unwrap(), raw);
    let batch = p.join("batch");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
        .env("PATH", "")
        .current_dir(p)
        .arg("--run")
        .arg(&csv)
        .arg(&batch)
        .args(&layers)
        .status()
        .unwrap();
    assert!(status.success());
    let second: serde_json::Value =
        serde_json::from_slice(&fs::read(batch.join("model.json")).unwrap()).unwrap();
    for key in [
        "species",
        "input_sha256_csv_then_predictors",
        "seed",
        "presences",
        "background",
        "mean",
        "sd",
    ] {
        assert_eq!(j[key], second[key]);
    }
    for key in ["auc", "tss", "kappa", "threshold"] {
        assert!(
            (j["metrics"][key].as_f64().unwrap() - second["metrics"][key].as_f64().unwrap()).abs()
                < 1e-12
        );
    }
    for i in 0..2 {
        assert!(
            (j["fit"]["coefficients"][i].as_f64().unwrap()
                - second["fit"]["coefficients"][i].as_f64().unwrap())
            .abs()
                < 1e-12
        );
    }
    assert!(
        (j["fit"]["intercept"].as_f64().unwrap() - second["fit"]["intercept"].as_f64().unwrap())
            .abs()
            < 1e-12
    );
    assert_eq!(
        fs::read(out.join("probability.tif")).unwrap(),
        fs::read(batch.join("probability.tif")).unwrap()
    );
    let again = fs::read_to_string(batch.join("samples.csv")).unwrap();
    assert_eq!(table.lines().count(), again.lines().count());
    for (left, right) in table.lines().skip(1).zip(again.lines().skip(1)) {
        let a = left.split(',').collect::<Vec<_>>();
        let b = right.split(',').collect::<Vec<_>>();
        assert_eq!(&a[..6], &b[..6]);
        assert_eq!(&a[7..], &b[7..]);
        assert!((a[6].parse::<f64>().unwrap() - b[6].parse::<f64>().unwrap()).abs() < 1e-12);
    }
    let out2 = p.join("second");
    fs::write(
        &csv,
        raw.replace("100.5", "103.5").replace("101.5", "102.5"),
    )
    .unwrap();
    run(&csv, &layers, &out2).unwrap();
    assert_ne!(
        fs::read(out.join("probability.tif")).unwrap(),
        fs::read(out2.join("probability.tif")).unwrap()
    );
    let bad = p.join("bad");
    layer(&b, 101., &ys);
    assert!(run(&csv, &layers, &bad).is_err());
    assert!(!bad.exists());
    fs::write(&b, "damaged").unwrap();
    assert!(run(&csv, &layers, &bad).is_err());
    layer(&b, 100., &ys);
    fs::write(&csv, raw.replace("100.5,3.5", "103.5,0.5")).unwrap();
    assert!(run(&csv, &layers, &bad).is_err());
    assert!(!bad.exists());
    let mixed = raw
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let status = if i == 0 {
                "presence"
            } else if i == 1 {
                "0"
            } else {
                "1"
            };
            format!("{line},{status}\n")
        })
        .collect::<String>();
    fs::write(&csv, mixed).unwrap();
    assert!(run(&csv, &layers, &bad).is_err());
    assert!(!bad.exists());
}
