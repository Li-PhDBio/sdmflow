use sdmflow_engine::{
    model_trait::TrainingData,
    trees::{TreeOptions, Trees},
};

#[test]
fn gbm_matches_seeded_bernoulli_subsampling_and_midpoint_routing() {
    // gbm 2.1.8 使用 set.seed(81)。奇数样本检验抽样数，第四棵树在 x=20 处分裂。
    let data = TrainingData {
        features: (1..=45).map(|i| vec![i as f64]).collect(),
        labels: (1..=45).map(|i| f64::from((i * 7) % 19 < 6)).collect(),
        variable_names: vec!["x".into()],
        weights: None,
        fold_ids: None,
    };
    let options = TreeOptions {
        trees: 4,
        gbm_min_leaf: 4,
        ..Default::default()
    };
    let model = Trees::train("GBM", &data, &options, 81).unwrap();
    for (x, expected) in [
        (1., 0.2821024579313159),
        (12., 0.26466780424696124),
        (17., 0.2795168932162997),
        (19., 0.3051431173275929),
        (20., 0.2770061738413658),
        (45., 0.2770061738413658),
    ] {
        let actual = model.predict(&[x]);
        assert!(
            (expected - actual).abs() < 1e-12,
            "x={x} expected {expected}, got {actual}"
        );
    }
}

#[test]
fn downsampled_vote_forest_counts_repeated_draws_in_root_class_mass() {
    // randomForest 4.7-1.2，set.seed(2)，每类有放回抽取 8 行。
    // 8/49 对应的浮点先验使逐次抽取和先按样本相加在第 7 棵树出现差异。
    let data = TrainingData {
        features: (1..=49)
            .map(|i| {
                [i, i * 13 % 53, i * 7 % 59, i * 5 % 61, i * 19 % 67]
                    .map(f64::from)
                    .to_vec()
            })
            .collect(),
        labels: (1..=49).map(|i| f64::from(i % 6 == 0)).collect(),
        variable_names: (1..=5).map(|i| format!("x{i}")).collect(),
        weights: None,
        fold_ids: None,
    };
    let options = TreeOptions {
        rf_reference: true,
        trees: 12,
        mtry: Some(1),
        min_leaf: 1,
        ..Default::default()
    };
    let model =
        sdmflow_engine::models::Fitted::configured("RFd", &data, 0., 0.025, &options, 2).unwrap();
    let expected = [
        3, 4, 3, 5, 3, 9, 8, 7, 4, 4, 6, 11, 4, 4, 3, 7, 3, 7, 6, 9, 4, 3, 6, 10, 0, 3, 4, 7, 1,
        10, 7, 5, 2, 5, 6, 9, 1, 2, 3, 3, 4, 9, 3, 7, 5, 3, 8, 11, 7,
    ];
    assert_eq!(data.features.len(), expected.len());
    for (x, yes) in data.features.iter().zip(expected) {
        assert_eq!(model.class_votes(x).unwrap(), [12 - yes, yes], "x={x:?}");
    }
}
