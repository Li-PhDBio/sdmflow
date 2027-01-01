//! Oracles from ENMeval 2.0.6, predicts 0.2-2, ecospat 4.1.4 on R 4.1.2.
use sdmflow_engine::enm_stats::*;
fn same(observed: f64, expected: f64) {
    assert!(
        (observed - expected).abs() < 2e-10,
        "{observed} != {expected}"
    );
}

#[test]
fn fixed_predictions_match_tune_train_and_validate() {
    let x = [0.12, 0.23, 0.35, 0.46, 0.58, 0.67, 0.8, 0.91];
    let y = [0.11, 0.12, 0.17, 0.23, 0.65, 0.92];
    let u = [0.1, 0.12, 0.19, 0.23, 0.39, 0.58, 0.7, 0.8, 0.81];
    let v = [0., 0.04, 0.07, 0.12, 0.16, 0.18, 0.27, 0.32];
    let training = train(&x, &u).unwrap();
    same(training.auc_train, 0.5833333333333334);
    same(training.cbi_train.unwrap(), 0.005);
    let a = fold(&x, &y, &u, &v, false, false).unwrap();
    same(a.auc_train, training.auc_train);
    same(a.auc_val, 0.6979166666666666);
    same(a.auc_diff, -0.11458333333333326);
    same(a.cbi_val.unwrap(), 0.4);
    same(a.or_mtp, 1. / 6.);
    same(a.or_10p.unwrap(), 0.5);
    assert_eq!(a.threshold_mtp, 0.12);
    assert_eq!(a.threshold_10p, Some(0.23));
    let j = fold(&x, &y, &u, &v, true, true).unwrap();
    assert_eq!(j.cbi_val, None);
    same(j.auc_diff, a.auc_diff.abs());
    let bg = [u.as_slice(), v.as_slice()].concat();
    let all = fold(&x, &y, &bg, &bg, true, false).unwrap();
    same(all.auc_train, 0.7316176470588235);
    same(all.auc_val, 0.553921568627451);
    same(all.auc_diff, 0.17769607843137247);
    same(all.cbi_val.unwrap(), 0.23);
    same(train(&x, &bg).unwrap().cbi_train.unwrap(), 0.41);
}

#[test]
fn omission_uses_an_order_statistic_and_strict_lower_ties() {
    for (n, expected) in [
        (2, 2.),
        (3, 2.),
        (9, 2.),
        (10, 2.),
        (11, 2.),
        (19, 2.),
        (20, 3.),
        (31, 4.),
    ] {
        let x = (1..=n).rev().map(|i| i as f64).collect::<Vec<_>>();
        let s = fold(
            &x,
            &[expected - 0.5, expected],
            &[0., 2.],
            &[0., 2.],
            true,
            false,
        )
        .unwrap();
        assert_eq!(s.threshold_10p, Some(expected));
        assert_eq!(s.or_10p, Some(0.5));
    }
    let s = fold(&[0.3], &[0.3], &[0.3], &[0.3], true, true).unwrap();
    assert_eq!(s.or_10p, None);
    assert_eq!(s.threshold_10p, None);
    same(s.or_mtp, 0.);
    same(s.auc_val, 0.5);
    assert!(train(&[], &[0.2]).is_err());
    assert!(fold(&[0.1, 0.2], &[f64::NAN], &[0.3], &[0.2], false, false).is_err());
}

#[test]
fn summaries_match_r_na_propagation_and_jackknife_variance() {
    let numbers = [0.17, 0.43, 0.51, 0.66].map(Some);
    let x = summary(&numbers, false).unwrap();
    same(x.avg.unwrap(), 0.4425);
    same(x.sd.unwrap(), 0.20516253719104438);
    let y = summary(&numbers, true).unwrap();
    same(y.sd.unwrap(), 0.30774380578656657);
    let partial = summary(&[Some(0.1), None], false).unwrap();
    assert_eq!(
        (partial.avg, partial.sd, partial.n, partial.valid),
        (None, None, 2, 1)
    );
    assert_eq!(summary(&[Some(0.8)], true).unwrap().sd, None);
    assert!(summary(&[Some(f64::INFINITY)], false).is_err());
}

fn draws(a: [f64; 4], b: [f64; 4]) -> Vec<Summary> {
    a.into_iter()
        .zip(b)
        .map(|(avg, sd)| Summary {
            avg: Some(avg),
            sd: Some(sd),
            n: 5,
            valid: 5,
        })
        .chain([Summary {
            avg: None,
            sd: None,
            n: 5,
            valid: 0,
        }])
        .collect()
}

#[test]
fn null_folds_expose_both_denominators_and_directional_tails() {
    let v = draws([0.4, 0.5, 0.52, 0.7], [0.12, 0.16, 0.18, 0.10]);
    let a = null_folds("auc.val", 0.61, &v).unwrap();
    same(a.null_mean.unwrap(), 0.53);
    same(a.null_sd.unwrap(), 0.03651483716701107);
    same(a.zscore.unwrap(), 2.1908902300206634);
    same(a.pvalue.unwrap(), 0.014_229_868_458_155_33);
    assert_eq!(a.direction, "upper");
    let simple = null_test(
        "auc.val",
        0.61,
        &v.iter().map(|s| s.avg).collect::<Vec<_>>(),
    )
    .unwrap();
    assert_ne!(a.null_sd, a.mean_sd);
    same(a.mean_sd.unwrap(), simple.null_sd.unwrap());
    same(a.mean_zscore.unwrap(), simple.zscore.unwrap());
    same(a.mean_pvalue.unwrap(), simple.pvalue.unwrap());
    assert_eq!((a.n, a.valid, a.valid_sd), (5, 4, 4));
    let b = null_folds(
        "auc.diff",
        0.19,
        &draws([0.28, 0.14, 0.17, 0.22], [0.31, 0.18, 0.17, 0.22]),
    )
    .unwrap();
    same(b.pvalue.unwrap(), 0.4222989622314105);
    let c = null_folds(
        "or.10p",
        0.15,
        &draws([0.3, 0.45, 0.15, 0.35], [0.25, 0.4, 0.12, 0.45]),
    )
    .unwrap();
    same(c.zscore.unwrap(), -1.0849418469635686);
    same(c.pvalue.unwrap(), 0.13897370612560406);
    assert_eq!(c.direction, "lower");
    let train = null_test(
        "auc.train",
        0.77,
        &[Some(0.58), Some(0.7), Some(0.72), Some(0.82), None],
    )
    .unwrap();
    same(train.pvalue.unwrap(), 0.254_634_933_978_438_7);
}

#[test]
fn nulls_never_claim_significance_from_degenerate_distributions() {
    let z = null_test("or.mtp", 0.1, &[Some(0.2), None, Some(0.2)]).unwrap();
    assert!(z.pvalue.is_none() && z.zscore.is_none());
    assert_eq!(z.null_sd, Some(0.));
    let empty = null_test("cbi.val", 0.4, &[None, None]).unwrap();
    assert_eq!(
        (empty.valid, empty.null_mean, empty.null_sd),
        (0, None, None)
    );
    assert!(null_test("unknown", 0., &[Some(0.1)]).is_err());
    assert!(null_test("cbi.train", 0.1, &[Some(f64::NAN)]).is_err());
}

#[test]
fn overlap_masks_before_normalizing_and_requires_positive_mass() {
    let x = [0.1, 0., 1., 0.4, f64::NAN, 2.];
    let y = [0.4, 0.4, 0., 0.9, 2., f64::NAN];
    let o = overlap(&x, &y).unwrap();
    assert_eq!(o.n, 4);
    same(o.d, 1. / 3.);
    same(o.i, 0.5009794328681196);
    let diag = overlap(&[f64::MAX; 2], &[2.; 2]).unwrap();
    same(diag.d, 1.);
    same(diag.i, 1.);
    let disjoint = overlap(&[1., 0.], &[0., 1.]).unwrap();
    same(disjoint.d, 0.);
    same(disjoint.i, 0.);
    for (x, y) in [
        (&[0.], &[1.]),
        (&[-1.], &[1.]),
        (&[f64::NAN], &[1.]),
        (&[f64::INFINITY], &[1.]),
    ] {
        assert!(overlap(x, y).is_err());
    }
}

#[test]
fn mess_preserves_ties_and_signed_extrapolation() {
    let m = Mess::new(&[
        vec![0., 10.],
        vec![1., 20.],
        vec![1., 30.],
        vec![3., 40.],
        vec![5., 50.],
    ])
    .unwrap();
    for (row, expected) in [
        ([-2., 12.], -40.),
        ([0., 20.], 40.),
        ([1., 26.], 80.),
        ([2., 35.], 80.),
        ([5., 42.], 0.),
        ([6., 64.], -35.),
    ] {
        same(m.score(&row).unwrap(), expected);
    }
    assert_eq!(m.details(&[1., 20.]).unwrap(), vec![80., 80.]);
    assert!(m.score(&[1.]).is_err());
    assert!(m.score(&[1., f64::INFINITY]).is_err());
    assert!(Mess::new(&[vec![0.], vec![0.]]).is_err());
    assert!(Mess::new(&[vec![0.], vec![0., 1.]]).is_err());
}

#[test]
fn clamping_is_directional_on_each_raw_axis() {
    let limits = [(Some(0.), None), (None, Some(50.))];
    assert_eq!(clamp_row(&[-2., 64.], &limits).unwrap(), [0., 50.]);
    assert_eq!(clamp_row(&[6., -1.], &limits).unwrap(), [6., -1.]);
    same(clamp(9., Some(4.), Some(4.)).unwrap(), 4.);
    same(clamp(8., None, None).unwrap(), 8.);
    assert!(clamp(1., Some(7.), Some(4.)).is_err());
    assert!(clamp(0., None, Some(f64::NAN)).is_err());
    assert!(clamp_row(&[1.], &limits).is_err());
}

#[test]
fn constant_fractional_null_values_are_exactly_degenerate() {
    let n = null_test("auc.val", 0.8, &[Some(0.1); 3]).unwrap();
    assert_eq!(n.null_mean, Some(0.1));
    assert_eq!(n.null_sd, Some(0.));
    assert_eq!(n.status, "zero_null_sd");
    assert_eq!(n.pvalue, None);
}

#[test]
fn train_and_holdout_support_are_validated_separately() {
    assert!(fold(&[0.1, 0.4], &[0.3], &[0.5], &[], true, false).is_err());
    assert!(train(&[0.1, 0.4], &[f64::INFINITY]).is_err());
    let m = train(&[0.4, 0.4], &[0.4, 0.4]).unwrap();
    assert_eq!(m.cbi_train, None);
    assert!(m.cbi_note.is_some());
    assert_eq!(m.auc_train, 0.5);
}

#[test]
fn null_averages_do_not_conceal_a_missing_variance_denominator() {
    let only_values = [0.3, 0.4, 0.7].map(|x| Summary {
        n: 1,
        valid: 1,
        sd: None,
        avg: Some(x),
    });
    let n = null_folds("auc.val", 0.6, &only_values).unwrap();
    assert_eq!((n.valid, n.valid_sd), (3, 0));
    assert_eq!(n.zscore, None);
    assert!(n.mean_zscore.is_some());
    assert!(null_folds(
        "or.mtp",
        0.4,
        &[Summary {
            n: 2,
            valid: 1,
            avg: Some(0.1),
            sd: Some(-0.2)
        }]
    )
    .is_err());
}
