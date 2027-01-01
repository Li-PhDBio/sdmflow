use sdmflow_engine::biomod_stats::{
    evaluate, Operation, Report, Request, MAX_ROWS, MAX_THRESHOLDS,
};
use serde_json::{json, Value};

fn run(cfg: Value) -> Report {
    let req: Request = serde_json::from_value(cfg).unwrap();
    evaluate(&req).unwrap()
}

#[test]
fn binary_threshold_reports_original_stat_and_presence_absence_ties() {
    let report = run(
        json!({"obs":[1,0,1,0,1,0,1,0],"fit":[0.2,0.1,0.5,0.5,0.6,0.9,0.8,0.2],"threshold":0.5,"metrics":["TSS","POFD","FAR"]}),
    );
    let tss = &report.results[0];
    assert_eq!(
        (tss.cutoff, tss.best_stat, tss.sensitivity, tss.specificity),
        (Some(0.5), Some(0.25), Some(50.), Some(75.))
    );
    assert_eq!(
        (report.results[1].raw_stat, report.results[1].best_stat),
        (Some(0.5), Some(0.5))
    );
    let direct = run(
        json!({"operation":"bm_CalculateStatBin","metrics":["TSS","FAR"],"contingency":{"tp":5,"tn":7,"fp":3,"fn":5}}),
    );
    assert_eq!(direct.results[1].best_stat, Some(0.375));
    assert_eq!(direct.results[1].raw_stat, Some(0.375));
    assert_eq!(direct.n_used, 20);
}

#[test]
fn binary_custom_grid_and_mpa_are_on_the_input_scale() {
    let cfg = json!({"obs":[1,0,1,0,1,0,1,0],"fit":[200,100,500,500,600,900,800,200],"threshold":[500,600],"mpa_perc":1.0,"metrics":["TSS","MPA"]});
    let out = run(cfg);
    assert_eq!(out.results[0].cutoff, Some(550.));
    let mpa = &out.results[1];
    assert_eq!(
        (mpa.cutoff, mpa.best_stat, mpa.sensitivity, mpa.specificity),
        (Some(200.), None, Some(75.), Some(50.))
    );
    let mut r = Request::default();
    for (a, b) in [
        (Some(0.), Some(0.)),
        (None, Some(0.3)),
        (Some(1.), None),
        (Some(1.), Some(1.)),
    ] {
        r.push_row(a, b).unwrap();
    }
    let out = evaluate(&r).unwrap();
    assert_eq!((out.n_input, out.n_used, out.omitted), (4, 2, 2));
}

#[test]
fn numeric_factor_and_binary_names_are_distinct() {
    let out = run(
        json!({"operation":"bm_CalculateStatAbun","obs":[0,1,2,2],"fit":[0,0,2,2],"levels":[0,1,2],"metrics":["Accuracy","Precision","Recall","F1"]}),
    );
    for (m, expected) in out.results.iter().zip([0.75, 0.5, 2. / 3., 4. / 7.]) {
        assert!((m.best_stat.unwrap() - expected).abs() < 1e-12);
    }
    let out = run(
        json!({"operation":"bm_FindOptimStat","obs":[1,0,1,0,1,0,1,0],"fit":[0.2,0.1,0.5,0.5,0.6,0.9,0.8,0.2],"metrics":["Rsquared_aj"],"k":9}),
    );
    assert!((out.results[0].best_stat.unwrap() - 4.382352941176471).abs() < 1e-12);
    assert!(!out.warnings.is_empty());
}

#[test]
fn transformation_never_reorders_missing_rows_or_filters_equality() {
    let mut r = Request {
        operation: Operation::BinaryTransformation,
        ..Default::default()
    };
    for v in [None, Some(0.4999), Some(0.5), Some(0.8)] {
        r.push_row(None, v).unwrap();
    }
    assert_eq!(evaluate(&r).unwrap().transformed, vec![None; 4]);
    let mut cfg = json!({"operation":"bm_BinaryTransformation","fit":r.fit,"threshold":0.5});
    assert_eq!(
        run(cfg.clone()).transformed,
        [None, Some(0.), Some(1.), Some(1.)]
    );
    cfg["do_filtering"] = json!(true);
    assert_eq!(run(cfg).transformed, [None, Some(0.), Some(0.5), Some(0.8)]);
}

#[test]
fn invalid_combinations_and_resource_excess_are_explicit() {
    for val in [
        json!({"metrics":["AIC"],"obs":[0,1],"fit":[0,1]}),
        json!({"metrics":["TSS"],"obs":[0,1],"fit":[0,1],"nb_thresh":MAX_THRESHOLDS+1}),
        json!({"metrics":["TSS"],"obs":[0,1],"fit":[0,1],"threshold":[]}),
        json!({"operation":"bm_BinaryTransformation","fit":[0,1],"threshold":[0.1,0.5]}),
        json!({"operation":"bm_CalculateStatBin","metrics":["F1"],"contingency":{"tp":1,"fp":2,"tn":3,"fn":4}}),
        json!({"metrics":["MPA"],"obs":[0,1],"fit":[0,1],"mpa_perc":1.1}),
    ] {
        let req: Request = serde_json::from_value(val).unwrap();
        assert!(evaluate(&req).is_err());
    }
    let mut req = Request {
        fit: vec![None; MAX_ROWS],
        ..Default::default()
    };
    assert!(req.push_row(None, None).is_err());
}

#[test]
fn optimal_median_can_be_different_from_the_scores_at_that_threshold() {
    // With nb.thresh=2 the reference expands and rounds the grid, then
    // reports the median of tied optima even when it was not a candidate.
    let report = run(
        json!({"obs":[1,0,1,0,1,0,1,0],"fit":[0.2,0.1,0.5,0.5,0.6,0.9,0.8,0.2],
        "metrics":["TSS","AUCroc","AUCprg","BOYCE","MPA"],"nb_thresh":2,
        "boyce_bg_env":[0.2,null,0.5],"mpa_perc":0.0}),
    );
    let m = &report.results;
    assert_eq!(
        (m[0].cutoff, m[0].best_stat, m[0].raw_stat),
        (Some(0.5), Some(0.), Some(0.25))
    );
    assert_eq!((m[1].cutoff, m[1].best_stat), (Some(0.35), Some(0.625)));
    assert_eq!(m[2].cutoff, Some(0.5));
    assert!((m[2].best_stat.unwrap() - 0.375).abs() < 1e-12);
    assert_eq!((m[3].cutoff, m[3].best_stat), (Some(0.14), Some(1.)));
    assert_eq!(m[4].cutoff, Some(0.8));
    assert!(report.warnings.iter().any(|v| v.contains("boyce.bg.env")));
}

#[test]
fn constants_infinite_ratios_and_missing_pairs_keep_explicit_status() {
    let out = run(json!({"obs":[0,1,0,1],"fit":[0.5,0.5,0.5,0.5],"metrics":["AUCroc","TSS","OR"]}));
    assert_eq!(out.results[0].status, "negative_infinite_cutoff");
    assert_eq!(out.results[0].cutoff, None);
    assert_eq!(out.results[0].best_stat, Some(0.5));
    assert_eq!(out.results[1].sensitivity, Some(0.));
    assert_eq!(out.results[2].status, "undefined");
    let perfect = run(json!({"obs":[0,0,1,1],"fit":[0,0.1,0.9,1],"metrics":["OR"]}));
    assert_eq!(perfect.results[0].status, "infinite");
    assert_eq!(perfect.results[0].cutoff, Some(0.505));
    let missing = run(json!({"obs":[null,1],"fit":[0.1,null],"metrics":["TSS"]}));
    assert_eq!((missing.n_used, missing.omitted), (0, 2));
    assert_eq!(missing.results[0].status, "missing_data");
}

#[test]
fn zero_cut_includes_zero_but_a_positive_cut_uses_strict_rates() {
    let out = run(json!({"obs":[0,0,1,1],"fit":[0.,0.5,0.5,1.],"threshold":0.}));
    assert_eq!(
        (out.results[0].sensitivity, out.results[0].specificity),
        (Some(100.), Some(0.))
    );
    let out = run(
        json!({"operation":"bm_CalculateStatBin","obs":[0,0,1,1],"fit":[0,0.5,0.5,1],"threshold":0.5,"metrics":["TSS","POFD"]}),
    );
    assert_eq!(
        (out.results[0].best_stat, out.results[1].raw_stat),
        (Some(0.5), Some(0.5))
    );
    let out = run(
        json!({"operation":"bm_CalculateStatAbun","obs":[0,1,null],"fit":[2,4,6],"metrics":["MAE","Max_error"]}),
    );
    assert_eq!(out.results[0].status, "missing_input");
    assert_eq!(out.results[1].best_stat, Some(3.));
}
