use sdmflow_engine::model_trait::TrainingData;
fn fixture(factors: bool) -> TrainingData {
    let mut features = Vec::new();
    let mut labels = Vec::new();
    for i in 0..120 {
        let mut row = vec![
            ((i * 17 % 137) as f64 - 60.) / 8.,
            ((i * 47 % 131) as f64 - 65.) / 8.,
            ((i * 31 % 127) as f64 - 50.) / 8.,
        ];
        let level = [2., 7., 42., 101.][i % 4];
        labels.push(f64::from(
            (row[0] > 1. && row[1] < 4.5 && level != 7.) || i % 19 == 0,
        ));
        if factors {
            row.push(level);
        }
        features.push(row);
    }
    let variable_names = (0..if factors { 4 } else { 3 })
        .map(|j| format!("v{j}"))
        .collect();
    TrainingData {
        features,
        labels,
        weights: None,
        fold_ids: None,
        variable_names,
    }
}
use sdmflow_desktop::{maxent_runner, project::Progress};
use sdmflow_engine::maxent::Maxent;

#[test]
#[ignore = "requires checksum-pinned Maxent 3.4.4 next to this test executable"]
fn java_enmeval_matches_threshold_only_and_categorical_predictions() {
    let dir = tempfile::tempdir().unwrap();
    let xy: Vec<_> = (0..120).map(|i| (i as f64, 0.)).collect();
    for (fc, rm, cat, add, n, raw, unclamped, logistic, cloglog) in [
        (
            "T",
            0.75,
            false,
            true,
            2,
            0.00287165050,
            0.00287165050,
            0.17276974022,
            0.18848569691,
        ),
        (
            "P",
            1.,
            false,
            true,
            3,
            0.00987226143,
            0.01555108465,
            0.52527159452,
            0.66927486658,
        ),
        (
            "LQHPT",
            0.5,
            true,
            true,
            33,
            0.04226739705,
            1.,
            0.7201499939,
            0.92371988297,
        ),
        (
            "T",
            1.5,
            true,
            false,
            2,
            0.01495796535,
            0.01495796535,
            0.51171958447,
            0.64936286211,
        ),
    ] {
        let data = fixture(cat);
        let cols: &[usize] = if cat { &[3] } else { &[] };
        let model = maxent_runner::train_enm(
            &data,
            &xy,
            dir.path(),
            &Progress::default(),
            fc,
            rm,
            cols,
            add,
        )
        .unwrap();
        let m: Maxent = serde_json::from_slice(&serde_json::to_vec(&model).unwrap()).unwrap();
        let row = &[-20., 1., -3., 101.][..data.n_features()];
        assert_eq!(m.ncoef_enm(), n, "{fc} {cat}");
        assert_eq!(m.coefficients_enm().len(), n);
        let imp = m.importance_enm().unwrap();
        assert_eq!(imp.len(), data.n_features());
        assert!((imp.iter().map(|v| v.contribution).sum::<f64>() - 100.).abs() < 0.01);
        for (output, clamp, expected) in [
            ("raw", true, raw),
            ("raw", false, unclamped),
            ("logistic", true, logistic),
            ("cloglog", true, cloglog),
        ] {
            let y = m.predict_enm(row, output, clamp).unwrap();
            assert!(
                (y - expected).abs() < 1e-7,
                "{fc} {cat} {output} {clamp}: {y} vs {expected}"
            );
        }
        let link = m.predict_enm(row, "link", true).unwrap();
        assert!((link.exp() - m.predict_enm(row, "raw", true).unwrap()).abs() < 1e-14);
    }
}
