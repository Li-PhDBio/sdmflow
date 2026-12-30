use sdmflow_engine::{
    model_trait::TrainingData,
    screen::{Screen, Selection},
};

fn names(labels: &[&str]) -> Vec<String> {
    labels.iter().map(|s| (*s).to_owned()).collect()
}
fn vif(limit: f64, protected: &[&str]) -> Screen {
    Screen {
        method: Default::default(),
        max_correlation: None,
        max_vif: Some(limit),
        protect: names(protected),
    }
}
fn input(rows: &[Vec<f64>], labels: &[&str]) -> TrainingData {
    TrainingData {
        features: rows.to_vec(),
        labels: vec![1.; rows.len()],
        weights: Some(vec![1.; rows.len()]),
        variable_names: names(labels),
        fold_ids: Some(vec![1; rows.len()]),
    }
}

#[test]
fn vif_alone_identifies_a_linear_combination_without_a_perfect_pair() {
    // Two orthogonal predictors and their sum. Neither component alone predicts the sum.
    let rows = [
        [-1., -1., -2., 0.],
        [-1., 1., 0., 1.],
        [1., -1., 0., 1.],
        [1., 1., 2., 0.],
    ];
    let labels = names(&["x", "y", "sum", "type"]);
    let run = |rule: Screen| {
        rule.select(
            &labels,
            &names(&["type"]),
            rows.iter().map(|r| r.as_slice()),
        )
    };
    let selection = run(vif(10., &["x", "y"])).unwrap();
    assert_eq!(selection.retained, names(&["x", "y", "type"]));
    assert_eq!(selection.indices, vec![0, 1, 3]);
    assert_eq!(selection.removed.len(), 1);
    assert_eq!(selection.removed[0].variable, "sum");
    assert_eq!(selection.removed[0].reason, "singular");
    assert!(selection.removed[0].value.is_none());
    let protected = run(vif(10., &["sum", "x"])).unwrap();
    assert_eq!(protected.retained, names(&["x", "sum", "type"]));
    assert!(run(vif(10., &["x", "y", "sum"]))
        .unwrap_err()
        .contains("SDMFLOW_SCREEN_PROTECTED"));
}

#[test]
fn vif_uses_the_training_variance_and_recomputes_after_each_removal() {
    // Pearson r = .8. Both initial VIFs are 1/(1-.8²) = 25/9.
    let rows = [[1., 1.], [2., 3.], [3., 2.], [4., 4.]].map(|[x, y]| [1e12 + x, 2. * y + 7.]);
    let run = |limit| {
        vif(limit, &["y"])
            .select(&names(&["x", "y"]), &[], rows.iter().map(|r| r.as_slice()))
            .unwrap()
    };
    let reduced = run(2.5);
    assert_eq!(reduced.indices, vec![1]);
    assert_eq!(reduced.removed[0].reason, "vif");
    assert!((reduced.removed[0].value.unwrap() - 25. / 9.).abs() < 1e-10);
    assert_eq!(run(25. / 9.).indices, vec![0, 1]);
    assert_eq!(run(2.5), reduced);
}

#[test]
fn exactly_one_is_an_inclusive_absolute_correlation_cutoff() {
    let rule = Screen {
        method: Default::default(),
        max_correlation: Some(1.),
        max_vif: None,
        protect: names(&["x"]),
    };
    let rows = [[1., -1.], [2., -2.], [3., -3.]];
    let selected = rule
        .select(
            &names(&["x", "negative"]),
            &[],
            rows.iter().map(|r| r.as_slice()),
        )
        .unwrap();
    assert_eq!(selected.retained, names(&["x"]));
    assert_eq!(selected.removed[0].against.as_deref(), Some("x"));
    assert_eq!(selected.removed[0].reason, "correlation");
}

#[test]
fn malformed_or_unusable_inputs_do_not_silently_select_a_model() {
    let labels = names(&["a", "b"]);
    let constant = [[4., 9.]; 4];
    let run = |rule: Screen| rule.select(&labels, &[], constant.iter().map(|r| r.as_slice()));
    assert!(run(vif(2., &[]))
        .unwrap_err()
        .contains("SDMFLOW_SCREEN_EMPTY"));
    assert!(run(vif(2., &["b"]))
        .unwrap_err()
        .contains("SDMFLOW_SCREEN_PROTECTED"));
    assert!(run(vif(2., &["other"]))
        .unwrap_err()
        .contains("SDMFLOW_SCREEN_UNKNOWN"));
    for limit in [0., 0.99, f64::INFINITY, f64::NAN] {
        assert!(run(vif(limit, &[]))
            .unwrap_err()
            .contains("SDMFLOW_SCREEN_THRESHOLD"));
    }
    for limit in [None, Some(0.), Some(1.1), Some(f64::NAN)] {
        assert!(run(Screen {
            method: Default::default(),
            max_correlation: limit,
            max_vif: None,
            protect: vec![]
        })
        .is_err());
    }
    let short = [[1., 2.], [3., 4.]];
    assert!(vif(2., &[])
        .select(&labels, &[], short.iter().map(|r| r.as_slice()))
        .unwrap_err()
        .contains("SDMFLOW_SCREEN_DATA"));
    let invalid = [[0., 1.], [1., 2.], [3., f64::NAN]];
    assert!(vif(2., &[])
        .select(&labels, &[], invalid.iter().map(|r| r.as_slice()))
        .is_err());
}

fn mapping() -> Selection {
    let rows = [[5., 1., 2.], [5., 2., 1.], [5., 3., 3.], [5., 4., 2.]];
    vif(100., &[])
        .select(
            &names(&["flat", "a", "b"]),
            &[],
            rows.iter().map(|r| r.as_slice()),
        )
        .unwrap()
}

#[test]
fn screening_compaction_validates_all_rows_before_touching_the_input() {
    let selection = mapping();
    assert_eq!(selection.indices, vec![1, 2]);
    let mut bad = input(&[vec![5., 10., 20.], vec![5.]], &["flat", "a", "b"]);
    let before = bad.clone();
    assert!(selection.reduce(&mut bad).is_err());
    assert_eq!(bad.features, before.features);
    assert_eq!(bad.variable_names, before.variable_names);
    let mut valid = input(
        &[vec![5., 10., 20.], vec![5., 15., 30.]],
        &["flat", "a", "b"],
    );
    selection.reduce(&mut valid).unwrap();
    assert_eq!(valid.variable_names, names(&["a", "b"]));
    assert_eq!(valid.features, [vec![10., 20.], vec![15., 30.]]);
    assert_eq!(valid.labels, vec![1., 1.]);
    assert_eq!(valid.weights, Some(vec![1., 1.]));
}

#[test]
fn projection_rejects_inconsistent_index_maps() {
    let mut selection = mapping();
    let mut scratch = [0.; 24];
    assert_eq!(
        selection.project(&[5., 7., 9.], &mut scratch),
        Some(&[7., 9.][..])
    );
    assert!(selection.project(&[5., 7.], &mut scratch).is_none());
    for indices in [vec![], vec![2, 1], vec![1, 1], vec![1, 3], vec![1]] {
        selection.indices = indices;
        assert!(
            selection.project(&[5., 7., 9.], &mut scratch).is_none(),
            "{:?}",
            selection.indices
        );
    }
}

#[test]
fn duplicate_protected_variables_and_mislabeled_maps_are_rejected() {
    let names = names(&["flat", "a", "b"]);
    assert!(vif(5., &["a", "a"])
        .validate(&names)
        .unwrap_err()
        .contains("SCREEN_DUPLICATE"));
    let mut selection = mapping();
    assert!(selection.validate_for(&names).is_ok());
    selection.retained.swap(0, 1);
    assert!(selection.validate_for(&names).is_err());
}
