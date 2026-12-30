use sdmflow_engine::screen::Screen;
use serde_json::json;

fn select(method: &str, threshold: f64, raw: &[[f64; 2]]) -> sdmflow_engine::screen::Selection {
    let s: Screen = serde_json::from_value(
        json!({"method":method,"max_correlation":threshold,"protect":["x"]}),
    )
    .unwrap();
    s.select(
        &["x".into(), "y".into()],
        &[],
        raw.iter().map(|r| r.as_slice()),
    )
    .unwrap()
}
#[test]
fn monotonic_order_differs_from_linear_strength() {
    let raw = [
        [1., 1.],
        [2., 4.],
        [3., 9.],
        [4., 16.],
        [5., 25.],
        [6., 36.],
        [7., 49.],
        [8., 64.],
    ];
    assert_eq!(select("pearson", 0.99, &raw).indices, [0, 1]);
    assert_eq!(select("spearman", 0.99, &raw).indices, [0]);
}
#[test]
fn average_tied_ranks_and_negative_zero() {
    let raw = [
        [-0., 10.],
        [0., 10.],
        [1., 7.],
        [2., 8.],
        [3., 5.],
        [4., 5.],
    ];
    let a = select("spearman", 0.8, &raw);
    let rx: [f64; 6] = [1.5, 1.5, 3., 4., 5., 6.];
    let ry: [f64; 6] = [5.5, 5.5, 3., 4., 1.5, 1.5];
    let ss = |v: [f64; 6]| v.iter().map(|x| (x - 3.5).powi(2)).sum::<f64>();
    let rho = rx
        .iter()
        .zip(ry)
        .map(|(x, y)| (x - 3.5) * (y - 3.5))
        .sum::<f64>()
        / (ss(rx) * ss(ry)).sqrt();
    assert!((a.removed[0].value.unwrap() - rho.abs()).abs() < 1e-12);
    assert_eq!(a.removed[0].reason, "spearman");
}
#[test]
fn vif_keeps_its_original_scale_and_unknown_methods_fail_closed() {
    let s: Screen = serde_json::from_value(json!({"method":"spearman","max_vif":100.0})).unwrap();
    let d = [
        [1., 1.],
        [2., 4.],
        [3., 9.],
        [4., 16.],
        [5., 25.],
        [6., 36.],
        [7., 49.],
        [8., 64.],
    ];
    assert_eq!(
        s.select(
            &["x".into(), "y".into()],
            &[],
            d.iter().map(|x| x.as_slice())
        )
        .unwrap()
        .indices,
        [0, 1]
    );
    assert!(
        serde_json::from_value::<Screen>(json!({"method":"other","max_correlation":0.8})).is_err()
    );
    let old: Screen = serde_json::from_value(json!({"max_correlation":0.9})).unwrap();
    assert!(serde_json::to_value(old).unwrap().get("method").is_none());
}
