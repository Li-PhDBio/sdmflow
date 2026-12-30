use sdmflow_desktop::project::{prepare, restore, Progress, Project};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

const SUMMARY: &str = "predictor_summary.csv";
const CORRS: &str = "predictor_correlations.csv";

fn build(root: &Path, name: &str, content: &str, mut cfg: Value) -> (PathBuf, bool) {
    let input = root.join(format!("{name}.csv"));
    fs::write(&input, content).unwrap();
    cfg["observations"] = json!(input);
    cfg["response"] = json!("binary");
    cfg["models"] = json!([]);
    let p: Project = serde_json::from_value(cfg).unwrap();
    let out = root.join(name);
    let checked = prepare(&p, &out, &Progress::default()).unwrap();
    assert_eq!(fs::read_to_string(input).unwrap(), content);
    (out, checked.validation_ready)
}

fn fold(dir: &Path, file: &str, k: usize) -> Vec<csv::StringRecord> {
    let mut reader = csv::Reader::from_path(dir.join(file)).unwrap();
    let expected = if file == SUMMARY {
        "job,pa,cv,fold,n_train,variable,type,mean,sd,min,max,vif,status"
    } else {
        "job,pa,cv,fold,n_train,variable_x,variable_y,pearson,status"
    };
    assert_eq!(
        reader
            .headers()
            .unwrap()
            .iter()
            .collect::<Vec<_>>()
            .join(","),
        expected
    );
    reader
        .records()
        .map(Result::unwrap)
        .filter(|row| row[3].parse::<usize>().unwrap() == k)
        .collect()
}

fn near(actual: &str, expected: f64) {
    let value = actual.parse::<f64>().unwrap();
    assert!((value - expected).abs() < 1e-10, "{value} vs {expected}");
}

#[test]
fn predictor_qc_uses_only_its_training_partition_and_preserves_raw_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let input="species,response,fold,temp,rain,flat,cover\nsp,1,1,20,70,7,1\nsp,0,1,30,80,7,2\nsp,0,2,1,1,7,1\nsp,1,2,2,3,7,2\nsp,0,2,3,2,7,1\nsp,1,2,4,4,7,2\n";
    let mut cfg =
        json!({"cv":"user","table_columns":["temp","rain","flat","cover"],"categorical":["cover"]});
    let (before, ok) = build(root, "before", input, cfg.clone());
    assert!(ok);
    let first = fold(&before, SUMMARY, 1);
    assert_eq!(first.len(), 4);
    let t = &first[0];
    assert_eq!(
        t.iter().take(7).collect::<Vec<_>>(),
        ["PA1_RUN1", "1", "1", "1", "4", "temp", "continuous"]
    );
    near(&t[7], 2.5);
    near(&t[8], (5.0_f64 / 3.).sqrt());
    near(&t[9], 1.);
    near(&t[10], 4.);
    near(&t[11], 25. / 9.);
    assert_eq!(&t[12], "ok");
    near(&first[1][11], 25. / 9.);
    assert_eq!(&first[2][12], "constant");
    assert_eq!(&first[2][11], "");
    near(&first[2][8], 0.);
    assert_eq!(&first[3][12], "categorical");
    assert!(first[3].iter().skip(7).take(5).all(str::is_empty));
    let pairs = fold(&before, CORRS, 1);
    assert_eq!(pairs.len(), 6);
    near(&pairs[0][7], 0.8);
    assert_eq!(&pairs[0][8], "ok");
    assert_eq!((&pairs[1][7], &pairs[1][8]), ("", "constant"));
    assert_eq!((&pairs[2][7], &pairs[2][8]), ("", "categorical"));
    let outside = root.join("external.csv");
    fs::write(
        &outside,
        "species,response,temp,rain,flat,cover\nsp,0,3000,10,7,1\nsp,1,2500,20,7,2\n",
    )
    .unwrap();
    cfg["evaluation"] = json!(outside);
    let changed = input
        .replace("20,70", "876500,-550")
        .replace("30,80", "-123466,777");
    let (after, ok) = build(root, "after", &changed, cfg);
    assert!(ok);
    assert_eq!(first, fold(&after, SUMMARY, 1));
    assert_eq!(pairs, fold(&after, CORRS, 1));
    assert_ne!(fold(&before, SUMMARY, 2), fold(&after, SUMMARY, 2));
    let html = fs::read_to_string(before.join("report.html")).unwrap();
    assert!(html.contains(SUMMARY) && html.contains(CORRS));
    assert!(restore(&before).unwrap().is_some());
    fs::write(before.join(CORRS), "tampered").unwrap();
    assert!(restore(&before).is_err());
}

#[test]
fn a_dependent_pair_does_not_erase_an_independent_vif() {
    let tmp = tempfile::tempdir().unwrap();
    let input="species,response,fold,a,b,c\nsp,1,1,0,1,2\nsp,0,1,2,3,0\nsp,0,2,1,-2,1\nsp,1,2,2,-4,-1\nsp,0,2,3,-6,-1\nsp,1,2,4,-8,1\n";
    let (out, _) = build(
        tmp.path(),
        "rank",
        input,
        json!({"cv":"user","table_columns":["a","b","c"]}),
    );
    let vars = fold(&out, SUMMARY, 1);
    for row in &vars[..2] {
        assert_eq!((&row[11], &row[12]), ("", "collinear"));
    }
    near(&vars[2][11], 1.);
    assert_eq!(&vars[2][12], "ok");
    let pairs = fold(&out, CORRS, 1);
    near(&pairs[0][7], -1.);
    assert_eq!(&pairs[0][8], "collinear");
    near(&pairs[1][7], 0.);
    let tiny = fold(&out, SUMMARY, 2);
    assert_eq!(
        (&tiny[0][4], &tiny[0][11], &tiny[0][12]),
        ("2", "", "insufficient_rows")
    );
    assert_eq!(&fold(&out, CORRS, 2)[0][8], "insufficient_rows");
}

#[test]
fn repeated_holdouts_keep_training_only_rows_and_task_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let input="species,response,a,_allData_RUN1,_allData_RUN2\nsp,0,1000000000001,1,0\nsp,1,1000000000002,1,0\nsp,0,1000000000003,1,1\nsp,1,1000000000004,1,1\nsp,0,1000000000005,0,1\nsp,1,1000000000006,0,1\n";
    let (out, ok) = build(
        tmp.path(),
        "repeat",
        input,
        json!({"cv":"calibration","table_columns":["a"]}),
    );
    assert!(ok);
    for cv in 1..=2 {
        let job = format!("PA1_RUN{cv}");
        let d = out.join(&job);
        let rows = fold(&d, SUMMARY, 1);
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(&r[0], job);
        assert_eq!(&r[2], cv.to_string());
        assert_eq!(&r[4], "4");
        near(&r[7], 1e12 + if cv == 1 { 2.5 } else { 4.5 });
        near(&r[8], (5.0_f64 / 3.).sqrt());
        near(&r[11], 1.);
        assert!(fold(&d, CORRS, 1).is_empty());
    }
}

#[test]
fn multivariate_dependence_survives_merging_separate_training_folds() {
    let tmp = tempfile::tempdir().unwrap();
    let mut data =
        String::from("species,response,fold,a,b,sum,independent\nsp,0,1,9,8,4,2\nsp,1,1,5,4,1,8\n");
    for k in 2..=3 {
        for (a, b) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
            let large = 1_000_000_000_000i64 + a;
            data.push_str(&format!(
                "sp,{},{k},{large},{b},{},{}\n",
                usize::from(b > 0),
                a + b,
                a * b
            ));
        }
    }
    let (out, ok) = build(
        tmp.path(),
        "linear",
        &data,
        json!({"cv":"user","table_columns":["a","b","sum","independent"]}),
    );
    assert!(ok);
    let vars = fold(&out, SUMMARY, 1);
    assert_eq!(&vars[0][4], "8");
    near(&vars[0][7], 1e12);
    near(&vars[0][8], (8.0_f64 / 7.).sqrt());
    for r in &vars[..3] {
        assert_eq!((&r[11], &r[12]), ("", "collinear"));
    }
    near(&vars[3][11], 1.);
    let pairs = fold(&out, CORRS, 1);
    assert_eq!(pairs.len(), 6);
    assert!(pairs.iter().all(|r| &r[8] == "ok"));
    near(&pairs[1][7], std::f64::consts::FRAC_1_SQRT_2);
}

#[test]
fn failed_checks_keep_empty_training_diagnostics_without_fabricating_zeroes() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = json!({"cv":"calibration","calibration_column":"train","table_columns":["a","b"]});
    let data = "species,response,train,a,b\nsp,0,0,10,20\nsp,1,0,11,21\n";
    let (out, ok) = build(tmp.path(), "empty", data, cfg);
    assert!(!ok);
    let summary = fold(&out, SUMMARY, 1);
    assert_eq!(summary.len(), 2);
    assert_eq!(&summary[0][4], "0");
    assert!(summary[0].iter().skip(7).take(5).all(str::is_empty));
    assert_eq!(&summary[0][12], "insufficient_rows");
    let pairs = fold(&out, CORRS, 1);
    assert_eq!((&pairs[0][7], &pairs[0][8]), ("", "insufficient_rows"));
}
