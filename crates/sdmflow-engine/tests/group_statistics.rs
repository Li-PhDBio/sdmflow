use sdmflow_engine::analysis::{importance, metrics, shuffle, Summary};

#[test]
fn statistics_keep_missing_values_out_of_sample_sd_and_quartiles() {
    let s = Summary::from_scores(&[Some(1.), Some(2.), None, Some(3.), Some(4.)]).unwrap();
    assert_eq!(
        (s.count, s.missing, s.mean, s.q25, s.median, s.q75),
        (4, 1, Some(2.5), Some(1.75), Some(2.5), Some(3.25))
    );
    assert!((s.sd.unwrap() - (5.0 / 3.0f64).sqrt()).abs() < 1e-14);
    assert!(Summary::from_scores(&[Some(0.)]).unwrap().sd.is_none());
    assert!(Summary::from_scores(&[None, None]).unwrap().mean.is_none());
    assert!(Summary::from_scores(&[Some(f64::NAN)]).is_err());
    assert!(Summary::from_scores(&[Some(f64::INFINITY)]).is_err());
}

#[test]
fn targets_are_distinct_from_training_cutoffs() {
    let list = metrics("binary").unwrap();
    assert_eq!(list.len(), 16);
    for (metric, target) in [
        ("OR", 1e6),
        ("BIAS", 1.),
        ("FAR", 0.),
        ("POFD", 0.),
        ("MPA", 1.),
    ] {
        assert_eq!(
            list.iter().find(|m| m.key == metric).unwrap().target,
            target
        );
    }
    assert_eq!(metrics("count").unwrap().len(), 6);
    assert_eq!(metrics("ordinal").unwrap().len(), 4);
    assert!(metrics("unknown").is_err());
}

#[test]
fn permutation_has_stable_seeds_and_spearman_ties() {
    let x = [0., 0., 1., 2.];
    let y = [1., 1., 2., 9.];
    assert_eq!(importance(&x, &y, true).unwrap(), Some(0.));
    assert!(importance(&x, &y, false).unwrap().unwrap() > 0.);
    assert_eq!(importance(&x, &[2., 2., 0., 0.], false).unwrap(), Some(1.));
    assert_eq!(importance(&x, &[1.; 4], true).unwrap(), None);
    assert!(importance(&x, &[1.; 2], false).is_err());
    assert_eq!(shuffle(10, 42).unwrap(), [0, 4, 9, 7, 1, 3, 5, 8, 6, 2]);
}
