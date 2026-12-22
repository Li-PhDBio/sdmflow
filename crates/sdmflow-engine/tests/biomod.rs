use sdmflow_engine::evaluation::*;
use std::collections::BTreeMap;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../../validation/fixtures/", $name, ".csv"))
    };
}
fn rows(text: &str) -> Vec<Vec<f64>> {
    text.lines()
        .skip(1)
        .map(|l| l.split(',').map(|s| s.parse().unwrap()).collect())
        .collect()
}
fn check(expected: &str, got: &BTreeMap<String, Option<f64>>) {
    for row in expected.lines().skip(1) {
        let (key, v) = row.split_once(',').unwrap();
        let key = key.trim_matches('"');
        if v == "NA" {
            assert!(got[key].is_none());
            continue;
        }
        let value: f64 = v.parse().unwrap();
        assert!(
            (value - got[key].unwrap()).abs() < 1e-8,
            "{key} expected {value} got {:?}",
            got[key]
        );
    }
}
#[test]
fn binary_metrics_and_thresholds() {
    let data = rows(fixture!("threshold"));
    let labels: Vec<_> = data.iter().map(|row| row[0]).collect();
    let scores: Vec<_> = data.iter().map(|row| row[1]).collect();
    for r in &data {
        assert_eq!(threshold(r[1], 0.5, false), r[2]);
        assert_eq!(threshold(r[1], 0.5, true), r[3]);
    }
    let metrics = binary(&labels, &scores, 0.5).unwrap();
    check(fixture!("binary"), &metrics.biomod);
    assert!((metrics.raw["POFD"].unwrap() - 0.3).abs() < 1e-12);
    assert!((metrics.mpa_cutoff - 0.405).abs() < 1e-12);
    let optimum = optimal_tss(&labels, &scores, 100).unwrap();
    let refrow = fixture!("optimum")
        .lines()
        .nth(1)
        .unwrap()
        .split(',')
        .skip(1)
        .map(|s| s.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    assert!((optimum.0 - refrow[0]).abs() < 0.0005);
    assert!((optimum.1 - refrow[3]).abs() < 1e-8);
}
#[test]
fn nonbinary_metrics() {
    let measured = numeric(
        &[3., 1., 2., 5., 4., 7., 8.],
        &[2.2, 1., 2.7, 4.7, 4.3, 6.5, 7.9],
        2,
    )
    .unwrap();
    check(fixture!("numeric"), &measured);
    check(
        fixture!("classes"),
        &classes(
            &[0, 0, 1, 1, 1, 2, 2, 2, 2],
            &[0, 2, 1, 1, 0, 2, 2, 1, 1],
            3,
        )
        .unwrap(),
    );
    check(
        fixture!("unbalanced"),
        &classes(
            &[0, 0, 0, 0, 0, 0, 1, 1, 1, 2],
            &[0, 0, 0, 1, 1, 2, 0, 1, 2, 0],
            3,
        )
        .unwrap(),
    );
}
#[test]
fn range_size() {
    let mut r = Range::default();
    for t in rows(fixture!("change")) {
        assert_eq!(r.observe(t[0] > 0., t[1] > 0.), t[2] as i8);
    }
    let source = fixture!("range");
    for (key, value) in source
        .lines()
        .next()
        .unwrap()
        .split(',')
        .zip(&rows(source)[0])
    {
        assert_eq!(r.report()[key.trim_matches('"')], Some(*value));
    }
    assert_eq!(Range::default().report()["PercGain"], None);
}
#[test]
fn invalid_scores_are_rejected() {
    assert!(binary(&[0., 0.], &[0., 0.], 0.5).is_err());
    assert!(binary(&[1., 0.], &[0.], 0.5).is_err());
    assert!(binary(&[1., 0.], &[f64::NAN, 0.], 0.5).is_err());
    assert!(binary(&[1., 0.], &[1.5, 0.], 0.5).is_err());
    assert!(numeric(&[], &[], 1).is_err());
    assert!(classes(&[0, 1], &[1, 99], 2).is_err());
    assert!(optimal_tss(&[1., 0.], &[0.7, 0.3], 1).is_err());
}
