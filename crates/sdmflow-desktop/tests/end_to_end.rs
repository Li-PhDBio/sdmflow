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
    assert!(r.metrics["AUCroc"].unwrap() > 0.7);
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

#[test]
fn configured_real_absences_and_scenarios() {
    use sdmflow_desktop::project::{execute, Project};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let csv = root.join("observed.csv");
    let a = root.join("temp.tif");
    let next = root.join("future");
    fs::create_dir(&next).unwrap();
    let b = next.join("temp.tif");
    layer(
        &a,
        100.,
        &[
            1., 2., 3., 4., 1., 2., 3., 4., 1., 2., 3., 4., 1., 2., 3., 4.,
        ],
    );
    layer(
        &b,
        100.,
        &[
            4., 3., 2., 1., 4., 3., 2., 1., 4., 3., 2., 1., 4., 3., 2., 1.,
        ],
    );
    let mut raw = "species,longitude,latitude,presence,fold\n".to_owned();
    for i in 0..16 {
        let label = if i == 2 || i == 6 || i % 4 < 2 { 1 } else { 0 };
        raw.push_str(&format!(
            "A,{},{},{},{}\n",
            100.5 + (i % 4) as f64,
            3.5 - (i / 4) as f64,
            label,
            1 + i / 4
        ));
    }
    fs::write(&csv, &raw).unwrap();
    let mut config: Project = serde_json::from_value(serde_json::json!({
        "observations":csv,"layers":[a],"scenarios":{"future":[b]},"models":["GLM","SRE"],
        "cv":"user","response":"binary","sre_quantile":0.0,"weights":"uniform","cutoff":0.6
    }))
    .unwrap();
    let out = root.join("run");
    let progress = sdmflow_desktop::project::Progress::default();
    progress.cancel();
    assert!(sdmflow_desktop::project::run_with(&config, &out, &progress).is_err());
    assert!(!out.exists());
    let res = execute(&config, &out).unwrap();
    assert_eq!((res.presences, res.background), (10, 6));
    for name in [
        "project.json",
        "metrics.json",
        "samples.csv",
        "models.json",
        "current/mean.tif",
        "future/mean.tif",
        "future/change.tif",
        "future/range.json",
        "current/GLM.tif",
        "current/SRE.tif",
        "current/binary.tif",
        "current/filtered.tif",
    ] {
        assert!(out.join(name).is_file(), "{name}");
    }
    let changes: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("future/range.json")).unwrap()).unwrap();
    let n: u64 = ["Stable_Abs", "Stable_Pres", "Gain", "Loss"]
        .iter()
        .map(|k| changes[k].as_f64().unwrap() as u64)
        .sum();
    assert_eq!(n, 16);
    assert_eq!(changes["Gain"].as_f64(), Some(4.));
    assert_eq!(changes["Stable_Pres"].as_f64(), Some(8.));
    assert_eq!(changes["Loss"].as_f64(), Some(4.));
    assert!(execute(&config, &out).is_err());
    let saved = Project::load(&out.join("project.json")).unwrap();
    let next_run = root.join("reopening");
    execute(&saved, &next_run).unwrap();
    let audit: serde_json::Value =
        serde_json::from_slice(&fs::read(next_run.join("audit.json")).unwrap()).unwrap();
    assert_eq!(audit["reused_folds"], 8);
    assert_eq!(
        fs::read(out.join("samples.csv")).unwrap(),
        fs::read(next_run.join("samples.csv")).unwrap()
    );
    let mut modified = saved.clone();
    modified.ridge = 1.2;
    let after = root.join("new_parameters");
    execute(&modified, &after).unwrap();
    let changed: serde_json::Value =
        serde_json::from_slice(&fs::read(after.join("audit.json")).unwrap()).unwrap();
    assert_eq!(changed["reused_folds"], 0);
    assert!(out.join("importance.csv").exists());
    assert!(out.join("curves.csv").exists());
    assert!(out.join("report.md").exists());
    let html = fs::read_to_string(out.join("report.html")).unwrap();
    for word in ["<svg", "GLM", "SRE", "future", "AUCroc", "TSS"] {
        assert!(html.contains(word), "{word}")
    }
    assert!(!html.contains("<script"));
    assert!(out.join("residuals.csv").exists());
    let reload = root.join("reload");
    let progress = sdmflow_desktop::project::Progress::default();
    sdmflow_desktop::project::forecast(&out, &[a.clone()], &reload, &progress).unwrap();
    assert_eq!(
        fs::read(out.join("current/mean.tif")).unwrap(),
        fs::read(reload.join("current/mean.tif")).unwrap()
    );
    let saved_bytes = fs::read(out.join("models.json")).unwrap();
    fs::write(out.join("models.json"), "{}").unwrap();
    assert!(sdmflow_desktop::project::forecast(
        &out,
        &[a.clone()],
        &root.join("corrupt"),
        &progress
    )
    .is_err());
    assert!(!root.join("corrupt").exists());
    fs::write(out.join("models.json"), saved_bytes).unwrap();
    config.scenarios.insert("../unsafe".into(), vec![b.clone()]);
    assert!(execute(&config, &root.join("bad")).is_err());
    assert!(!root.join("unsafe").exists());
    config.scenarios.clear();
    fs::write(&csv, raw.replace(",0,", ",1,")).unwrap();
    assert!(execute(&config, &root.join("bad")).is_err());
}

#[test]
fn numeric_and_factor_projects() {
    use sdmflow_desktop::project::{execute, Project};
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let csv = r.join("obs.csv");
    let env = r.join("bio.tif");
    layer(
        &env,
        100.,
        &[
            1., 2., 3., 4., 1., 2., 3., 4., 1., 2., 3., 4., 1., 2., 3., 4.,
        ],
    );
    for family in ["abundance", "count", "relative", "multiclass", "ordinal"] {
        let categorical = matches!(family, "multiclass" | "ordinal");
        let mut text = "species,longitude,latitude,response,fold\n".to_owned();
        for i in 0..16 {
            let x = i % 4;
            let y = match family {
                "relative" => format!("{}", (x + 1) as f64 / 5.),
                "ordinal" | "multiclass" => (x % 3).to_string(),
                _ => (x + 1).to_string(),
            };
            text.push_str(&format!(
                "sp,{},{},{},{}\n",
                100.5 + x as f64,
                3.5 - (i / 4) as f64,
                y,
                1 + i / 4
            ));
        }
        fs::write(&csv, text).unwrap();
        let cfg = Project {
            observations: csv.clone(),
            layers: vec![env.clone()],
            response: family.to_owned(),
            cv: "user".into(),
            weights: "uniform".into(),
            models: if categorical {
                vec!["CTA".into()]
            } else {
                vec!["GLM".into()]
            },
            ensemble: if categorical {
                "EMmode".into()
            } else {
                "EMmean".into()
            },
            ..Project::default()
        };
        let out = r.join(family);
        execute(&cfg, &out).unwrap();
        let m = fs::read_to_string(out.join("metrics.json")).unwrap();
        assert!(m.contains(if categorical { "Accuracy" } else { "RMSE" }));
        assert!(!m.contains("AUCroc"));
        assert!(out.join("current/prediction.tif").is_file());
        assert!(!out.join("current/binary.tif").exists());
    }
}

#[test]
fn repeated_holdout_and_nested_tuning_leave_no_in_sample_predictions() {
    use sdmflow_desktop::project::{execute, Project};
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let csv = r.join("obs.csv");
    let env = r.join("temp.tif");
    let second = r.join("humid.tif");
    let mut x = [0.; 16];
    let mut y = [0.; 16];
    let mut text = "species,longitude,latitude\n".to_string();
    for i in 0..16 {
        x[i] = i as f32;
        y[i] = ((i * 11) % 17) as f32;
        if i % 2 == 0 {
            text.push_str(&format!(
                "sp,{},{}\n",
                100.5 + (i % 4) as f64,
                3.5 - (i / 4) as f64
            ));
        }
    }
    fs::write(&csv, text).unwrap();
    layer(&env, 100., &x);
    layer(&second, 100., &y);
    let cfg: Project = serde_json::from_value(
        serde_json::json!({"observations":csv,"layers":[env,second],"models":["GLM"],"cv":"random",
        "training_fraction":0.75,"pa_repetitions":2,"cv_repetitions":2,"tune":true,"background":6}),
    )
    .unwrap();
    let out = r.join("batch");
    execute(&cfg, &out).unwrap();
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("runs.json")).unwrap()).unwrap();
    assert_eq!(index.as_array().unwrap().len(), 4);
    let mut holdouts = Vec::new();
    for record in index.as_array().unwrap() {
        let d = out.join(record["directory"].as_str().unwrap());
        let mut reader = csv::Reader::from_path(d.join("samples.csv")).unwrap();
        let h = reader.headers().unwrap().clone();
        let col = h.iter().position(|x| x == "oof_GLM").unwrap();
        let mut ids = vec![];
        for row in reader.records() {
            let row = row.unwrap();
            if &row[5] == "0" {
                assert!(row[col].is_empty())
            } else {
                assert!(row[col].parse::<f64>().unwrap().is_finite());
                ids.push(row[0].to_string())
            }
        }
        assert!(ids.len() >= 2 && ids.len() < 14);
        holdouts.push(ids);
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(d.join("metrics.json")).unwrap()).unwrap();
        assert!(
            report["GLM"]["tuning"][0]["candidates"]
                .as_array()
                .unwrap()
                .len()
                >= 2
        );
    }
    assert_ne!(holdouts[0], holdouts[1]);
}
