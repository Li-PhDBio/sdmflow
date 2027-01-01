use sdmflow_desktop::project::{biomod, Progress, Project};
use serde_json::{json, Value};
use std::{fs, path::Path};

const DATA:&str="taxon,obs,score,cur,later,v1,v2\nsp,1,0.9,0,0,2,7\nsp,1,0.7,1,2,4,6\nsp,0,0.3,2,1,3,7\nsp,1,0.6,4,4,6,5\nsp,0,0.1,NA,4,12,66\nsp,0,0.4,0,3,9,8\nsp,0,NA,8,4,7,9\nsp,1,0.8,2,NA,8,4\n";
fn job(d: &Path, tool: Value) -> Project {
    let path = d.join("data.csv");
    fs::write(&path, DATA).unwrap();
    serde_json::from_value(json!({"observations":path,"biomod":tool})).unwrap()
}
fn run(d: &Path, p: &Project) -> Value {
    let out = d.join("answer");
    biomod::run(p, &out, &Progress::default()).unwrap();
    assert!(out.join("artifacts.json").is_file());
    serde_json::from_slice(&fs::read(out.join("biomod.json")).unwrap()).unwrap()
}
#[test]
fn threshold_search_handles_missing_pairs_and_exports_the_real_cutoff() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let p = job(
        d,
        json!({"tool":"statistics","observed":"obs","predicted":"score","settings":{"operation":"bm_FindOptimStat","metrics":["TSS","KAPPA"],"threshold":0.5}}),
    );
    let r = run(d, &p);
    assert_eq!(r["n_used"], 7);
    assert_eq!(r["omitted"], 1);
    assert_eq!(r["results"][0]["best_stat"], 1.);
    assert_eq!(r["results"][0]["cutoff"], 0.5);
    assert!(d.join("answer/statistics.csv").is_file());
}
#[test]
fn transformation_is_aligned_and_does_not_turn_missing_scores_into_zeroes() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let p = job(
        d,
        json!({"tool":"statistics","predicted":"score","settings":{"operation":"bm_BinaryTransformation","threshold":0.7}}),
    );
    let r = run(d, &p);
    assert_eq!(r["n_input"], 8);
    let mut csv = csv::Reader::from_path(d.join("answer/transformed.csv")).unwrap();
    let values = csv
        .records()
        .map(|v| v.unwrap()[2].to_string())
        .collect::<Vec<_>>();
    assert_eq!(values, ["1", "1", "0", "0", "0", "0", "", "1"]);
}
#[test]
fn standalone_numeric_change_honors_the_joint_scale_and_common_mask() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let p = job(
        d,
        json!({"tool":"range","current":["cur"],"future":["later"],"basis":"numeric"}),
    );
    let r = run(d, &p);
    let row = &r["comparisons"][0];
    assert_eq!(row["common_cells"], 6);
    assert_eq!(row["biomod2"]["Loss"], 2.);
    assert_eq!(row["biomod2"]["Gain"], 2.);
    assert_eq!(row["biomod2"]["PercLoss"], 66.667);
    let mut csv = csv::Reader::from_path(d.join("answer/range_values.csv")).unwrap();
    let values = csv.records().map(|v| v.unwrap()).collect::<Vec<_>>();
    assert_eq!(values.len(), 8);
    assert_eq!(&values[1][3], "0.125");
    assert_eq!(&values[7][2], "");
}
#[test]
fn sre_outputs_the_quantiles_and_new_predictions_without_needing_absences() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut p = job(d, json!({"tool":"sre","observed":"obs"}));
    p.table_columns = vec!["v1".into(), "v2".into()];
    p.sre_quantile = 0.25;
    let future = d.join("points.csv");
    fs::write(&future, "v2,v1\n5,5\n20,5\nNA,5\n").unwrap();
    p.scenarios.insert("future".into(), vec![future]);
    let r = run(d, &p);
    assert_eq!(r["occurrences"], 4);
    assert_eq!(r["limits"][0]["lower"], 3.5);
    assert_eq!(r["limits"][0]["upper"], 6.5);
    let mut table = csv::Reader::from_path(d.join("answer/future/predictions.csv")).unwrap();
    let rows = table
        .records()
        .map(|v| v.unwrap()[1].to_string())
        .collect::<Vec<_>>();
    assert_eq!(rows, ["1", "0", ""]);
}
#[test]
fn stratified_calibration_helper_is_reproducible_and_rejects_arbitrary_values() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let p = job(d, json!({"tool":"sample","observed":"obs","ratio":0.625}));
    let r = run(d, &p);
    assert_eq!(r["calibration"], 5);
    assert_eq!(r["validation"], 3);
    assert_eq!(r["calibration_presences"], 3);
    let mut bad = p;
    bad.biomod = Some(
        serde_json::from_value(json!({"tool":"sample","observed":"v1","ratio":0.25})).unwrap(),
    );
    let reject = d.join("bad");
    assert!(biomod::run(&bad, &reject, &Progress::default()).is_err());
    assert!(!reject.exists())
}

#[test]
fn sre_does_not_hide_bad_numbers_behind_a_missing_first_value() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut p = job(d, json!({"tool":"sre","observed":"obs"}));
    p.table_columns = vec!["v1".into(), "v2".into()];
    let source = d.join("scenario.csv");
    p.scenarios.insert("future".into(), vec![source.clone()]);
    for (i, entry) in ["NA,invalid", "invalid,NA"].iter().enumerate() {
        fs::write(&source, format!("v1,v2\n{entry}\n")).unwrap();
        let out = d.join(format!("bad{i}"));
        assert!(
            biomod::run(&p, &out, &Progress::default()).is_err(),
            "{entry}"
        );
        assert!(!out.exists())
    }
}
