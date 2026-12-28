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
        "current/EMciInf.tif",
        "current/EMciSup.tif",
        "current/EMcv.tif",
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
    let restored = sdmflow_desktop::project::restore(&out).unwrap().unwrap();
    assert_eq!(restored.metrics, res.metrics);
    assert_eq!(restored.presences, res.presences);
    assert!(restored.width > 0 && !restored.preview.is_empty());
    let map_bytes = fs::read(out.join("current/probability.tif")).unwrap();
    fs::write(out.join("current/probability.tif"), b"corrupt").unwrap();
    assert!(sdmflow_desktop::project::restore(&out).is_err());
    fs::write(out.join("current/probability.tif"), map_bytes).unwrap();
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

#[test]
fn user_background_external_and_raster_mask() {
    use sdmflow_desktop::project::{execute, Project};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let a = root.join("rain.tif");
    let x: [f32; 16] = std::array::from_fn(|i| i as f32);
    layer(&a, 100., &x);
    let csv = root.join("obs.csv");
    let eval = root.join("eval.csv");
    let mut rows = "species,longitude,latitude,response,pa1,pa2,fold\n".to_string();
    for i in 0..14 {
        let y = if i < 6 { "1" } else { "NA" };
        let g1 = usize::from(i < 10);
        let g2 = usize::from(i < 6 || i >= 10);
        rows.push_str(&format!(
            "sp,{},{},{y},{g1},{g2},{}\n",
            100.5 + (i % 4) as f64,
            3.5 - (i / 4) as f64,
            i % 2 + 1
        ));
    }
    fs::write(&csv, rows).unwrap();
    fs::write(
        &eval,
        "species,longitude,latitude,response\nsp,102.5,0.5,0\nsp,103.5,0.5,1\n",
    )
    .unwrap();
    let p:Project=serde_json::from_value(serde_json::json!({"observations":csv,"evaluation":eval,
        "layers":[a],"response":"presence","pseudo_absence":"user","pa_repetitions":2,"cv":"user","models":["GLM"],"em_by":"all"})).unwrap();
    let dir = root.join("output");
    execute(&p, &dir).unwrap();
    for i in 1..=2 {
        let sub = dir.join(format!("PA{i}_RUN1"));
        let a: serde_json::Value =
            serde_json::from_slice(&fs::read(sub.join("audit.json")).unwrap()).unwrap();
        assert_eq!(a["n_presences"], 6);
        assert_eq!(a["n_negative"], 4);
        assert_eq!(
            fs::read_to_string(sub.join("external.csv"))
                .unwrap()
                .lines()
                .count(),
            3
        );
        assert!(sub.join("external_metrics.json").exists());
    }
    assert!(dir.join("ensembles/all/current/probability.tif").is_file());
    fs::write(
        &eval,
        "species,longitude,latitude,response\nsp,100.5,3.5,0\nsp,103.5,0.5,1\n",
    )
    .unwrap();
    let err = execute(&p, &root.join("bad")).unwrap_err().to_string();
    assert!(err.contains("SDMFLOW_EVALUATION_OVERLAP"));
}

#[test]
fn tabular_predictors_work_without_fake_coordinates() {
    use sdmflow_desktop::project::{execute, forecast, Progress, Project};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let obs = root.join("table.csv");
    let mut raw = String::from("species,response,fold,var_a,var_b\n");
    for i in 0..40 {
        raw.push_str(&format!(
            "one,{},{},{},{}\n",
            i % 2,
            1 + i / 10,
            i,
            (i * 7) % 11
        ));
    }
    fs::write(&obs, &raw).unwrap();
    let p:Project=serde_json::from_value(serde_json::json!({"observations":obs,"response":"binary","cv":"user","weights":"uniform","models":["GLM","SRE"],"table_columns":["var_a","var_b"]})).unwrap();
    let out = root.join("out");
    execute(&p, &out).unwrap();
    let rows = fs::read_to_string(out.join("samples.csv")).unwrap();
    assert_eq!(rows.lines().count(), 41);
    assert_eq!(rows.lines().nth(1).unwrap().split(',').nth(2), Some(""));
    let next = root.join("pred.csv");
    fs::write(&next, "var_b,var_a\n3,6\n0,1\n").unwrap();
    let stage = root.join("reapply");
    forecast(&out, &[next], &stage, &Progress::default()).unwrap();
    assert_eq!(
        fs::read_to_string(stage.join("current/predictions.csv"))
            .unwrap()
            .lines()
            .count(),
        3
    );
    assert!(!stage.join("current/probability.tif").exists());
    let mut configured = p.clone();
    configured.models = vec!["GLM".into()];
    configured.formula = "quadratic".into();
    configured.interactions = 1;
    configured.curve_fixed = "median".into();
    configured.bivariate = true;
    configured.surface_points = 21;
    let advanced = root.join("polynomial");
    execute(&configured, &advanced).unwrap();
    let lines = fs::read_to_string(advanced.join("bivariate.csv")).unwrap();
    assert_eq!(lines.lines().count(), 1 + 21 * 21);
    assert!(advanced.join("bivariate.html").is_file());
}

#[test]
fn audit_threshold_does_not_see_outer_labels() {
    use sdmflow_desktop::project::{execute, Project};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let csv = root.join("fold.csv");
    let mut cutoffs = vec![];
    for change in [false, true] {
        let mut rows = String::from("species,response,fold,var_x\n");
        for i in 0..60 {
            let fold = i % 3 + 1;
            let label = usize::from((i % 10 >= 6) ^ (change && fold == 1));
            rows.push_str(&format!("sp,{label},{fold},{}\n", i % 10));
        }
        fs::write(&csv, rows).unwrap();
        let p: Project = serde_json::from_value(
            serde_json::json!({"observations":csv,"table_columns":["var_x"],"models":["GLM"],
            "response":"binary","weights":"uniform","cv":"user","auto_threshold":true}),
        )
        .unwrap();
        let out = root.join(format!("run{change}"));
        execute(&p, &out).unwrap();
        let result: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("metrics.json")).unwrap()).unwrap();
        cutoffs.push(
            result["GLM"]["folds"][0]["training_cutoff"]
                .as_f64()
                .unwrap(),
        );
    }
    assert_eq!(cutoffs[0], cutoffs[1]);
}

#[test]
fn native_tune_records_inner_scores_for_all_models() {
    use sdmflow_desktop::project::{execute, Project};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let file = root.join("grid.csv");
    let mut data = "species,response,fold,var_t,var_r\n".to_string();
    for i in 0..68 {
        let label = usize::from(i % 7 >= 3);
        data.push_str(&format!("sp,{label},{},{},{}\n", i % 2 + 1, i % 7, i % 11));
    }
    fs::write(&file, data).unwrap();
    let names = [
        "GLM", "SRE", "RF", "RFd", "GBM", "XGBOOST", "ANN", "DNN", "FDA", "GAM", "MARS", "MAXNET",
        "CTA",
    ];
    let cfg: Project = serde_json::from_value(
        serde_json::json!({"observations":file,"models":names,"response":"binary","cv":"user",
        "table_columns":["var_t","var_r"],"weights":"uniform","tune":true,"tuning_metric":"TSS",
        "tree":{"trees":3},"parameters":{"epochs":3},"grid":{"GLM":[0.25,0.5],"RF":[2,4]}}),
    )
    .unwrap();
    let out = root.join("result");
    execute(&cfg, &out).unwrap();
    let metrics: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("metrics.json")).unwrap()).unwrap();
    for k in names {
        let selected = metrics[k]["tuning"].as_array().unwrap();
        assert_eq!(selected.len(), 3);
        assert_eq!(selected[0]["metric"], "TSS");
        assert!(selected[0]["candidates"].as_array().unwrap().len() >= 2);
        assert_eq!(selected[0]["n_train"], 34);
    }
    assert_eq!(metrics["GLM"]["tuning"][0]["candidates"][0]["value"], 0.25);
    assert_eq!(metrics["GLM"]["base_settings"]["ridge"], 1.);
    for (algo, key) in [
        ("GLM", "/ridge"),
        ("RF", "/tree/depth"),
        ("SRE", "/sre_quantile"),
        ("DNN", "/parameters/dnn_layers/0"),
    ] {
        for record in metrics[algo]["tuning"].as_array().unwrap() {
            let fold = record["holdout"].as_u64().unwrap() as usize;
            let row = if fold == 0 {
                &metrics[algo]
            } else {
                &metrics[algo]["folds"][fold - 1]
            };
            let actual = row["effective_settings"]
                .pointer(key)
                .unwrap()
                .as_f64()
                .unwrap();
            assert_eq!(Some(actual), record["chosen"].as_f64());
            if fold > 0 {
                let path = out.join(format!("folds/RUN{fold}/{algo}/metrics.json"));
                let saved: serde_json::Value =
                    serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                assert_eq!(saved["effective_settings"], row["effective_settings"]);
            }
        }
    }
    let html = fs::read_to_string(out.join("report.html")).unwrap();
    assert!(fs::read_to_string(out.join("report.md"))
        .unwrap()
        .contains("实际采用"));
    assert!(html.contains("调参前") && html.contains("实际采用") && html.contains("ridge"));
    let replay = root.join("replay");
    execute(&cfg, &replay).unwrap();
    assert_eq!(
        fs::read(out.join("metrics.json")).unwrap(),
        fs::read(replay.join("metrics.json")).unwrap()
    );
}

#[test]
fn explicit_resampling_supports_shifted_continuous_and_categorical_layers() {
    use sdmflow_desktop::project::{execute, Project};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let a = root.join("first.tif");
    let b = root.join("second.tif");
    let values: [f32; 16] = std::array::from_fn(|i| i as f32);
    layer(&a, 100., &values);
    layer(&b, 100.25, &values);
    let csv = root.join("points.csv");
    let mut raw = String::from("species,presence,fold,longitude,latitude\n");
    for i in 0..16 {
        raw.push_str(&format!(
            "a,{},{},{},{}\n",
            i % 2,
            i / 4 + 1,
            100.5 + (i % 4) as f64,
            3.5 - (i / 4) as f64
        ));
    }
    fs::write(&csv, raw).unwrap();
    let mut p = Project {
        observations: csv,
        response: "binary".into(),
        cv: "user".into(),
        models: vec!["GLM".into()],
        layers: vec![a, b],
        ..Project::default()
    };
    assert!(execute(&p, &root.join("strict")).is_err());
    for method in ["nearest", "bilinear"] {
        p.alignment = method.into();
        let out = root.join(method);
        execute(&p, &out).unwrap();
        let mut table = csv::Reader::from_path(out.join("samples.csv")).unwrap();
        let index = table
            .headers()
            .unwrap()
            .iter()
            .position(|k| k == "var_second")
            .unwrap();
        for (i, r) in table.records().enumerate() {
            let expected = i as f64
                - if method == "bilinear" && i % 4 != 0 {
                    0.25
                } else {
                    0.
                };
            assert!((r.unwrap()[index].parse::<f64>().unwrap() - expected).abs() < 1e-8)
        }
    }
}

#[test]
fn installation_never_changes_path_or_replaces_projects() {
    let loader = include_str!("../../../install.bat").to_ascii_lowercase();
    for forbidden in ["setx ", "%userprofile%", "copy /y", "reg add"] {
        assert!(!loader.contains(forbidden));
    }
    let package = include_str!("../../../packaging/windows.nsi").to_ascii_lowercase();
    assert!(package.contains("requestexecutionlevel user"));
    assert!(package.contains("setoverwrite off"));
    assert!(!package.contains("rmdir /r "));
    assert!(!package.contains("writeregstr"));
}

#[test]
fn forecast_checks_saved_baseline_and_template_before_comparing() {
    use sdmflow_desktop::project::{execute, forecast, Progress, Project};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let now = root.join("temp.tif");
    let next = root.join("future/temp.tif");
    fs::create_dir(root.join("future")).unwrap();
    let template = root.join("grid.tif");
    let data = (0..16).map(|i| (i % 4) as f32).collect::<Vec<_>>();
    layer(&now, 100., &data);
    layer(&next, 100., &data.iter().rev().copied().collect::<Vec<_>>());
    fs::copy(&now, &template).unwrap();
    let csv = root.join("sites.csv");
    for response in ["binary", "ordinal"] {
        let mut s = String::from("species,longitude,latitude,response,fold\n");
        for i in 0..16 {
            let value = if response == "binary" {
                usize::from(i % 4 < 2)
            } else {
                (i % 4).min(2)
            };
            s.push_str(&format!(
                "S,{},{},{},{}\n",
                100.5 + (i % 4) as f64,
                3.5 - (i / 4) as f64,
                value,
                1 + i / 4
            ));
        }
        fs::write(&csv, s).unwrap();
        let p:Project=serde_json::from_value(serde_json::json!({
            "observations":csv,"layers":[now],"models":["CTA"],"template":template,"cv":"user","response":response,
            "weights":"uniform","ensemble":if response=="binary"{"EMmean"}else{"EMmode"},
            "tree":{"cta_min_leaf":1,"cta_min_split":2,"cta_xval":0},"importance_reps":0
        })).unwrap();
        let dir = root.join(response);
        execute(&p, &dir).unwrap();
        let run = |parent: &Path, output: &str| {
            forecast(
                parent,
                std::slice::from_ref(&next),
                &dir.join(output),
                &Progress::default(),
            )
        };
        run(&dir, "valid").unwrap();
        let base = dir.join(if response == "binary" {
            "current/binary.tif"
        } else {
            "current/prediction.tif"
        });
        let original = fs::read(&base).unwrap();
        fs::copy(&next, &base).unwrap();
        let error = run(&dir, "corrupt")
            .err()
            .expect("replaced baseline must never be trusted")
            .to_string();
        assert!(error.contains("SDMFLOW_BASELINE"), "{error}");
        assert!(!dir.join("corrupt").exists());
        fs::remove_file(&base).unwrap();
        assert!(run(&dir, "missing").is_err());
        assert!(!dir.join("missing").exists());
        fs::write(&base, original).unwrap();
        let fold = dir.join("folds/RUN1/CTA");
        run(&fold, "fold-replay").unwrap();
        assert!(!dir.join("fold-replay/current/change.tif").exists());
        fs::copy(&next, &template).unwrap();
        for source in [&dir, &fold] {
            let error = run(source, "template-failure").err().unwrap().to_string();
            assert!(error.contains("SDMFLOW_TEMPLATE"), "{error}");
            assert!(!dir.join("template-failure").exists());
        }
        fs::copy(&now, &template).unwrap();
        run(&dir, "restored").unwrap();
        assert_eq!(
            fs::read(dir.join("valid/current/change.tif")).unwrap(),
            fs::read(dir.join("restored/current/change.tif")).unwrap()
        );
    }
}

#[test]
fn assembly_digests_follow_the_sorted_projection_layers() {
    use sdmflow_desktop::project::{execute, forecast, reassemble, Progress, Project};
    use sha2::{Digest, Sha256};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let a = root.join("temp.tif");
    let b = root.join("precip.tif");
    layer(
        &a,
        100.,
        &(0..16).map(|i| (i % 4) as f32).collect::<Vec<_>>(),
    );
    layer(
        &b,
        100.,
        &(0..16).map(|i| (i % 5) as f32).collect::<Vec<_>>(),
    );
    let csv = root.join("sites.csv");
    let mut s = String::from("species,longitude,latitude,response,fold\n");
    for i in 0..16 {
        s.push_str(&format!(
            "S,{},{},{},{}\n",
            100.5 + (i % 4) as f64,
            3.5 - (i / 4) as f64,
            usize::from(i % 4 < 2),
            1 + i / 4
        ));
    }
    fs::write(&csv, s).unwrap();
    let mut p: Project = serde_json::from_value(serde_json::json!({
        "observations":csv,"layers":[a,b],"models":["GLM","SRE"],"cv":"user","response":"binary",
        "weights":"uniform","importance_reps":0
    }))
    .unwrap();
    let source = root.join("original");
    execute(&p, &source).unwrap();
    p.member_source = "folds".into();
    p.em_by = "all".into();
    p.selection_dataset = "validation".into();
    let out = root.join("reversed");
    let layers = [b, a];
    reassemble(&source, &p, &layers, &out, &Progress::default()).unwrap();
    let audit: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("assembly.json")).unwrap()).unwrap();
    for (i, path) in audit["configuration"]["layers"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let data = fs::read(path.as_str().unwrap()).unwrap();
        assert_eq!(
            audit["layer_sha256"][i],
            format!("{:x}", Sha256::digest(data))
        );
    }
    let ensemble = out.join("ensembles/all");
    forecast(
        &ensemble,
        &layers,
        &root.join("valid"),
        &Progress::default(),
    )
    .unwrap();
    fs::copy(&layers[0], ensemble.join("current/binary.tif")).unwrap();
    assert!(forecast(
        &ensemble,
        &layers,
        &root.join("wrong"),
        &Progress::default()
    )
    .is_err());
    assert!(!root.join("wrong").exists());
}

#[test]
fn packed_geo_tiff_is_scaled_before_prediction_and_resampling() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let base = root.join("x.tif");
    let next = root.join("packed/x.tif");
    fs::create_dir(root.join("packed")).unwrap();
    let raw = (0..16)
        .map(|i| if i == 15 { -9999. } else { i as f32 })
        .collect::<Vec<_>>();
    layer(&base, 100., &raw);
    let pack = |xml: &str| {
        let mut e = TiffEncoder::new(File::create(&next).unwrap()).unwrap();
        let mut img = e.new_image::<Gray32Float>(4, 4).unwrap();
        let d = img.encoder();
        d.write_tag(Tag::ModelPixelScaleTag, &[1., 1., 0.][..])
            .unwrap();
        d.write_tag(Tag::ModelTiepointTag, &[0., 0., 0., 100., 4., 0.][..])
            .unwrap();
        d.write_tag(
            Tag::GeoKeyDirectoryTag,
            &[
                1u16, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326,
            ][..],
        )
        .unwrap();
        d.write_tag(Tag::GdalNodata, "-9999").unwrap();
        d.write_tag(Tag::Unknown(42112), xml).unwrap();
        img.write_data(
            &raw.iter()
                .map(|v| if *v == -9999. { *v } else { (v + 4.) * 2. })
                .collect::<Vec<_>>(),
        )
        .unwrap();
    };
    pack(
        r#"<GDALMetadata><Item name="SCALE" sample="0" role="scale">5e-1</Item><Item role="offset" sample="0" name="OFFSET">-4</Item></GDALMetadata>"#,
    );
    let obs = root.join("records.csv");
    let mut text = String::from("species,longitude,latitude,response,fold\n");
    for i in 0..15 {
        text += &format!(
            "S,{},{},{},{}\n",
            100.5 + (i % 4) as f64,
            3.5 - (i / 4) as f64,
            usize::from(i > 6),
            i % 3 + 1
        );
    }
    fs::write(&obs, text).unwrap();
    let p:sdmflow_desktop::project::Project=serde_json::from_value(serde_json::json!({
        "observations":obs,"layers":[base],"scenarios":{"same":[next]},"cv":"user","response":"binary","models":["GLM"],"weights":"uniform","importance_reps":0
    })).unwrap();
    let out = root.join("model");
    sdmflow_desktop::project::execute(&p, &out).unwrap();
    assert_eq!(
        fs::read(out.join("current/probability.tif")).unwrap(),
        fs::read(out.join("same/probability.tif")).unwrap()
    );
    pack(r#"<GDALMetadata><Item name="SCALE" role="scale">NaN</Item></GDALMetadata>"#);
    assert!(sdmflow_desktop::project::execute(&p, &root.join("invalid")).is_err());
    assert!(!root.join("invalid").exists());
}
