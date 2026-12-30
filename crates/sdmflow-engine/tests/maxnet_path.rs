use sdmflow_engine::{
    model_trait::TrainingData, models::Fitted, options::Parameters, trees::TreeOptions,
};
use serde_json::json;

fn rows() -> TrainingData {
    let x: Vec<_> = (0..84)
        .map(|i| {
            let k = i as f64;
            vec![
                (k * 0.51).sin() + 0.03 * k,
                10. + (k + 1.).sqrt() + (k * 0.13).cos(),
            ]
        })
        .collect();
    let y = x
        .iter()
        .enumerate()
        .map(|(i, r)| f64::from(i % 5 == 0 || (r[0] > 1.9 && r[1] > 14.)))
        .collect();
    TrainingData {
        features: x,
        labels: y,
        weights: None,
        variable_names: vec!["x".into(), "z".into()],
        fold_ids: None,
    }
}
fn fit(d: &TrainingData, fc: &str) -> Result<Fitted, String> {
    let p: Parameters =
        serde_json::from_value(json!({"maxnet_solver":"glmnet","maxnet_features":fc})).unwrap();
    Fitted::binary_options("MAXNET", d, 0., 0., &TreeOptions::default(), 42, &p)
}
#[test]
fn five_feature_sets_match_independent_r_maxnet_014_and_reload() {
    let data = rows();
    let test = [
        [-5., 6.],
        [0., 13.],
        [1.2, 15.],
        [2., 16.5],
        [3.1, 14.1],
        [7., 27.],
    ];
    // Locked R maxnet 0.1.4 + glmnet 4.1-3, logistic, clamp, append presences, regmult 1.
    for (fc, count, truth) in [
        (
            "L",
            2,
            [
                0.1634852343817181,
                0.2354892190835325,
                0.3968670551942793,
                0.5222781412953957,
                0.6774680832059051,
                0.7151626182259536,
            ],
        ),
        (
            "LQ",
            3,
            [
                0.2719730801630284,
                0.2784789750100436,
                0.3645967894857629,
                0.486563508256697,
                0.6922828998223567,
                0.7633881207725921,
            ],
        ),
        (
            "LQP",
            2,
            [
                0.2755114732355466,
                0.293260914646421,
                0.3850165379976941,
                0.499617369670943,
                0.6630010027195665,
                0.7400445207056838,
            ],
        ),
        (
            "LQH",
            9,
            [
                0.5195645775410691,
                0.2672112885535402,
                0.3461111045156338,
                0.4873449625049128,
                0.6698996912103204,
                0.7233943030757332,
            ],
        ),
        (
            "LQPH",
            7,
            [
                0.4576154026952026,
                0.2888786226414499,
                0.3493222845883084,
                0.5076110799069122,
                0.6933690769528345,
                0.7307617293428705,
            ],
        ),
    ] {
        let m = fit(&data, fc).unwrap();
        let archived: Fitted = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
        assert_eq!(m.maxnet_ncoef().unwrap(), count, "{fc}");
        for (q, target) in test.iter().zip(truth) {
            let pred = m.predict(q);
            assert!(
                (pred - target).abs() < 1e-7,
                "{fc} {q:?} got {pred} expected {target}"
            );
            assert!((archived.predict(q) - pred).abs() < 1e-12);
        }
    }
}
#[test]
fn incompatible_weights_are_not_silently_dropped() {
    let mut data = rows();
    let mut weights = vec![1.; data.features.len()];
    weights[0] = 0.1;
    data.weights = Some(weights);
    assert!(fit(&data, "LQ").unwrap_err().contains("MAXNET_WEIGHTS"));
}
