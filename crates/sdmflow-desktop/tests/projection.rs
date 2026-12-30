use sdmflow_desktop::project::{execute, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};
fn data(dir: &Path) -> Value {
    let mut s = String::from("species,response,fold,a,b,lon,lat,train\n");
    for i in 0..180 {
        s.push_str(&format!(
            "sp,{},{},{},{},{},42,{}\n",
            usize::from(i >= 90),
            1 + i % 5,
            i,
            (7 * i) % 23,
            i as f64 / 10.,
            usize::from(i % 5 != 0)
        ));
    }
    let file = dir.join("obs.csv");
    fs::write(&file, s).unwrap();
    json!({"observations":file,"table_columns":["a","b"],"response":"binary","cv":"user","models":["CTA"],"weights":"uniform","importance_reps":0,"workers":2,"folds":5})
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn run(cfg: &Value, target: &Path) -> Result<(), String> {
    let p: Project = serde_json::from_value(cfg.clone()).map_err(|e| e.to_string())?;
    execute(&p, target).map(|_| ()).map_err(|e| e.to_string())
}
use std::fs::File;
use tiff::{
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
fn bare_portable_output() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    run(&data(d), &d.join("source")).unwrap();
    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
            .current_dir(d)
            .args(args)
            .output()
            .unwrap()
    };
    let result = cli(&["--portable", "source", "bare"]);
    assert!(result.status.success(), "{:?}", result);
    assert!(d.join("bare/portable.json").is_file());
    assert!(!cli(&["--portable", "source", "source/child"])
        .status
        .success());
}
#[test]
fn projection_table_calibration() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let mut cfg = data(d);
    cfg["binary_metrics"] = json!(["TSS", "KAPPA"]);
    cfg["filter_metrics"] = json!(["MPA"]);
    let out = d.join("training");
    run(&cfg, &out).unwrap();
    let hdr = fs::read_to_string(out.join("current/predictions.csv")).unwrap();
    let h = hdr.lines().next().unwrap();
    for col in [
        "binary_TSS",
        "binary_KAPPA",
        "filtered_MPA",
        "CTA_binary_TSS",
    ] {
        assert!(h.contains(col), "{h}");
    }
    assert!(!h.contains("filtered_TSS"));
    cfg["filter_metrics"] = json!(["TSS", "TSS"]);
    assert!(run(&cfg, &d.join("bad")).is_err());
}
#[test]
fn projection_stack_pairs() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let c = data(d);
    let dir = d.join("models");
    run(&c, &dir).unwrap();
    let mut a = [0f32; 16];
    a[0] = 1.;
    a[1] = 1.;
    a[2] = -9999.;
    let mut b = [0f32; 16];
    b[1] = 1.;
    b[2] = 1.;
    b[3] = 1.;
    for (name, vals) in [("a", a), ("b", b)] {
        fs::create_dir(d.join(name)).unwrap();
        layer(&d.join(name).join("CTA.tif"), 100., &vals);
    }
    let plan = json!({"binary_metrics":["TSS"],"filter_metrics":["KAPPA"],"range_pairs":[["a","b"],["b","a"]],"prediction_stacks":{"a":["a/CTA.tif"],"b":["b/CTA.tif"]}});
    let args = |cfg: &Value| {
        fs::write(d.join("batch.json"), cfg.to_string()).unwrap();
        std::process::Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
            .args(["--project-batch", "models", "batch.json", "result"])
            .current_dir(d)
            .output()
            .unwrap()
    };
    let mut bad = plan.clone();
    bad["range_pairs"] = json!([["a", "a"]]);
    assert!(!args(&bad).status.success());
    assert!(!d.join("result").exists());
    let status = args(&plan);
    assert!(status.status.success(), "{:?}", status);
    let j = read(&d.join("result/projection/index.json"));
    let changes = j["ranges"].as_array().unwrap();
    assert_eq!(
        changes.iter().filter(|r| r["target"] == "ensemble").count(),
        4
    );
    for row in changes
        .iter()
        .filter(|r| r["metric"] == "default" && r["target"] == "ensemble")
    {
        assert_eq!(row["common_cells"], 15);
        assert_eq!(row["Loss"], 1.0);
        assert_eq!(row["Gain"], 1.0);
    }
}

fn run_cli(dir: &Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_sdmflow-desktop"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn projected_cutoffs_are_attainable() {
    let y = [0., 1., 0., 1.];
    let p = [0.2, 0.4, 0.6, 0.8];
    let metrics = sdmflow_engine::evaluation::projection_optima(&y, &p, 100).unwrap();
    for key in ["TSS", "ACCURACY"] {
        let t = metrics[key].cutoff.unwrap();
        let correct = y
            .iter()
            .zip(p)
            .filter(|(a, v)| (**a == 1.) == (*v >= t))
            .count();
        assert_eq!(correct, 3);
        assert_eq!(
            metrics[key].score,
            Some(if key == "TSS" { 0.5 } else { 0.75 })
        );
    }
}
#[test]
fn a_reusable_fold_keeps_only_its_own_search_space() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut cfg = data(d);
    cfg["models"] = json!(["GLM", "SRE"]);
    cfg["tune"] = json!(true);
    cfg["search"] = json!({"GLM":{"axes":{"ridge":[0.1,1.0],"formula":["simple","quadratic"]},"budget":4,"folds":2}});
    let models = d.join("source");
    run(&cfg, &models).unwrap();
    let fold = models.join("folds/RUN1");
    assert_eq!(
        read(&fold.join("GLM/project.json"))["search"],
        cfg["search"]
    );
    assert!(read(&fold.join("SRE/project.json")).get("search").is_none());
    Project::load(&fold.join("SRE/project.json")).unwrap();
}

#[test]
fn stack_errors_identify_the_bad_record_and_keep_the_output_unpublished() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut cfg = data(d);
    cfg["models"] = json!(["GLM"]);
    run(&cfg, &d.join("source")).unwrap();
    let plan = json!({"prediction_stacks":{"current":["预测.csv"]}});
    fs::write(d.join("plan.json"), plan.to_string()).unwrap();
    for bad in ["1.001", "-0.001", "NaN", "oops"] {
        let content = format!("site,GLM\nnorth,0.25\nwest,{bad}\n");
        fs::write(d.join("预测.csv"), &content).unwrap();
        let result = run_cli(d, &["--project-batch", "source", "plan.json", "bad"]);
        let err = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success());
        for expected in [
            "SDMFLOW_INVALID_PREDICTION",
            "预测.csv",
            "第 3 行",
            "第 2 列",
            "GLM",
            bad,
            "[0, 1]",
        ] {
            assert!(err.contains(expected), "missing {expected} in {err}");
        }
        assert!(!err.contains("分类变量"));
        assert!(!d.join("bad").exists());
        assert_eq!(fs::read_to_string(d.join("预测.csv")).unwrap(), content);
    }
}

#[test]
fn model_batch_reuses_calibration_and_rejects_ambiguous_stacks() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let mut cfg = data(d);
    cfg["models"] = json!(["GLM", "CTA"]);
    cfg["ensemble"] = json!("EMca");
    cfg["cutoff"] = json!(0.73);
    run(&cfg, &d.join("source")).unwrap();
    let cmd = |cfg: Value, dst: &str| {
        fs::write(d.join("plan.json"), cfg.to_string()).unwrap();
        run_cli(d, &["--project-batch", "source", "plan.json", dst])
    };
    let ids = json!(["PA1_RUN1_GLM", "PA1_RUN2_GLM", "PA1_allRun_GLM"]);
    let status = cmd(
        json!({"projection_members":ids,"layers":["obs.csv"],"binary_metrics":["ACCURACY","TSS"]}),
        "env",
    );
    assert!(status.status.success(), "{status:?}");
    for i in 1..=3 {
        let path = d.join(format!("env/jobs/J{i:03}"));
        let mut csv = csv::Reader::from_path(path.join("current/predictions.csv")).unwrap();
        for row in csv.records() {
            let r = row.unwrap();
            assert_eq!(r[1], r[2]);
        }
        let cuts = read(&path.join("projection/thresholds.json"));
        assert_eq!(cuts["ensemble"], cuts["members"]["GLM"]);
        assert_eq!(cuts["ensemble"]["n"], if i == 3 { 180 } else { 144 });
    }
    fs::write(d.join("raw.csv"), "GLM\n0.2\n0.7\n").unwrap();
    let mut from_stack =
        json!({"projection_members":ids,"prediction_stacks":{"current":["raw.csv"]}});
    assert!(!cmd(from_stack.clone(), "ambiguous").status.success());
    assert!(!d.join("ambiguous").exists());
    fs::write(
        d.join("raw.csv"),
        "PA1_RUN1_GLM,PA1_RUN2_GLM,PA1_allRun_GLM\n0.2,0.4,0.6\n",
    )
    .unwrap();
    let status = cmd(from_stack.clone(), "mapped");
    assert!(status.status.success(), "{status:?}");
    for i in 1..=3 {
        let mut csv =
            csv::Reader::from_path(d.join(format!("mapped/jobs/J{i:03}/current/predictions.csv")))
                .unwrap();
        assert_eq!(
            csv.records().next().unwrap().unwrap()[2]
                .parse::<f64>()
                .unwrap(),
            f64::from(i) / 5.
        );
    }
    from_stack["projection_members"] = json!(["PA1_RUN1_GLM", "PA1_RUN1_GLM"]);
    assert!(!cmd(from_stack, "duplicate").status.success());
    assert!(!d.join("duplicate").exists());
    fs::write(d.join("source/catalog.json"), "{}").unwrap();
    assert!(!cmd(json!({"layers":["obs.csv"]}), "modified")
        .status
        .success());
    assert!(!d.join("modified").exists());
}
#[test]
fn zero_baseline_no_intersection_and_grid_shift() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    run(&data(d), &d.join("m")).unwrap();
    for (k, x, v) in [
        ("zero", 100., [0.; 16]),
        ("one", 100., [1.; 16]),
        ("shift", 100.5, [1.; 16]),
        (
            "a",
            100.,
            std::array::from_fn(|i| if i < 8 { 1. } else { -9999. }),
        ),
        (
            "b",
            100.,
            std::array::from_fn(|i| if i < 8 { -9999. } else { 1. }),
        ),
    ] {
        fs::create_dir(d.join(k)).unwrap();
        layer(&d.join(k).join("CTA.tif"), x, &v);
    }
    let cfg = json!({"prediction_stacks":{"current":["zero/CTA.tif"],"one":["one/CTA.tif"],"shift":["shift/CTA.tif"],"a":["a/CTA.tif"],"b":["b/CTA.tif"]},"range_pairs":[["current","one"],["one","current"],["a","b"],["a","shift"]]});
    fs::write(d.join("p.json"), cfg.to_string()).unwrap();
    let p = run_cli(d, &["--project-batch", "m", "p.json", "out"]);
    assert!(p.status.success(), "{p:?}");
    let r = read(&d.join("out/projection/index.json"));
    let v = r["ranges"].as_array().unwrap();
    assert_eq!(v[0]["Gain"], 16.);
    assert_eq!(v[0]["percentage_status"], "zero_baseline");
    assert!(v[0]["SpeciesRangeChange"].is_null());
    assert_eq!(v[1]["SpeciesRangeChange"], -100.);
    assert_eq!(v[2]["common_cells"], 0);
    assert_eq!(v[2]["status"], "no_common_cells");
    assert_eq!(v[3]["status"], "different_grid");
    assert!(v[3].get("folder").is_none());
    for x in &v[..3] {
        assert!(d
            .join("out/projection")
            .join(x["folder"].as_str().unwrap())
            .join("change.tif")
            .is_file());
    }
}

#[test]
fn stacked_member_masks_are_independent() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let mut cfg = data(d);
    cfg["models"] = json!(["GLM", "CTA"]);
    run(&cfg, &d.join("m")).unwrap();
    let mut a = [0.8; 16];
    a[0] = -9999.;
    let mut b = [0.6; 16];
    b[1] = -9999.;
    layer(&d.join("GLM.tif"), 100., &a);
    layer(&d.join("CTA.tif"), 100., &b);
    let p = json!({"prediction_stacks":{"current":["CTA.tif","GLM.tif"]},"binary_metrics":["TSS"]});
    fs::write(d.join("p.json"), p.to_string()).unwrap();
    let status = run_cli(d, &["--project-batch", "m", "p.json", "batch"]);
    assert!(status.status.success(), "{status:?}");
    let valid = |key: &str| {
        let f = d.join(format!("batch/jobs/J001/current/{key}.tif"));
        let mut dec = tiff::decoder::Decoder::new(File::open(f).unwrap()).unwrap();
        let tiff::decoder::DecodingResult::F32(v) = dec.read_image().unwrap() else {
            panic!()
        };
        v.into_iter().filter(|v| *v >= 0.).count()
    };
    assert_eq!(valid("GLM"), 15);
    assert_eq!(valid("CTA"), 15);
    assert_eq!(valid("GLM_binary_TSS"), 15);
    assert_eq!(valid("CTA_binary_TSS"), 15);
    assert_eq!(valid("probability"), 14);
}

#[test]
fn duplicate_scene_keys_do_not_discard_the_first_input() {
    for field in ["prediction_stacks", "scenarios"] {
        let payload = format!(r#"{{"{field}":{{"A":["one.tif"],"A":["two.tif"]}}}}"#);
        assert!(serde_json::from_str::<Project>(&payload).is_err());
    }
}

#[test]
fn grouped_refits_never_consume_fold_columns() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let status = run_cli(d, &["--example", "ex"]);
    assert!(status.status.success(), "{status:?}");
    let mut p = read(&d.join("ex/project.json"));
    p["folds"] = json!(2);
    p["models"] = json!(["GLM"]);
    p["pa_repetitions"] = json!(2);
    p["background_sizes"] = json!([100, 180]);
    p["em_by"] = json!("all");
    p["importance_reps"] = json!(0);
    fs::write(d.join("ex/test.json"), p.to_string()).unwrap();
    let status = run_cli(d, &["--project", "ex/test.json", "fit"]);
    assert!(status.status.success(), "{status:?}");
    fs::write(
        d.join("scores.csv"),
        "PA1_RUN1_GLM,PA2_RUN1_GLM,PA1_allRun_GLM,PA2_allRun_GLM\n0.125,0.25,0.75,0.875\n",
    )
    .unwrap();
    let q = json!({"prediction_stacks":{"one":["scores.csv"]},"projection_members":["PA1_RUN1_GLM","ensembles/all"]});
    fs::write(d.join("test.json"), q.to_string()).unwrap();
    let status = run_cli(d, &["--project-batch", "fit", "test.json", "new"]);
    assert!(status.status.success(), "{status:?}");
    for (idx, expected) in [(1, 0.125), (2, 0.8125)] {
        let mut csv =
            csv::Reader::from_path(d.join(format!("new/jobs/J{idx:03}/one/predictions.csv")))
                .unwrap();
        let k = csv
            .headers()
            .unwrap()
            .iter()
            .position(|v| v == "ensemble")
            .unwrap();
        assert_eq!(
            csv.records().next().unwrap().unwrap()[k]
                .parse::<f64>()
                .unwrap(),
            expected
        )
    }
}

#[test]
fn table_current_does_not_hide_another_raster() {
    use sdmflow_desktop::project::{project_batch, restore, Progress};
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    for name in ["a", "b"] {
        layer(&d.join(format!("{name}.tif")), 100., &[1.; 16]);
    }
    let mut cfg = data(d);
    cfg["scenarios"] = json!({"zzz":[d.join("a.tif"),d.join("b.tif")]});
    let source = d.join("source");
    let p: Project = serde_json::from_value(cfg).unwrap();
    let trained = execute(&p, &source).unwrap();
    assert!(trained.width > 0);
    assert!(restore(&source).unwrap().unwrap().width > 0);
    let mut batch = Project {
        layers: vec![p.observations.clone()],
        scenarios: p.scenarios.clone(),
        ..Default::default()
    };
    for name in ["aaa", "zzz"] {
        let view = project_batch(&source, &batch, &d.join(name), &Progress::default()).unwrap();
        assert_eq!(view.width, 4);
        batch.scenarios =
            std::collections::BTreeMap::from([("aaa".into(), p.scenarios["zzz"].clone())]);
    }
    batch.scenarios.clear();
    assert_eq!(
        project_batch(&source, &batch, &d.join("table"), &Progress::default())
            .unwrap()
            .width,
        0
    );
}
