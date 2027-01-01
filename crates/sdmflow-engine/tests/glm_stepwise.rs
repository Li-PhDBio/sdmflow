use sdmflow_engine::{
    design,
    model_trait::TrainingData,
    models::Fitted,
    options::{GlmTuning, Parameters},
    trees::TreeOptions,
};

fn fixture() -> TrainingData {
    let mut features = vec![];
    let mut labels = vec![];
    for i in 0..180 {
        let a = ((i * 37 % 181) as f64 - 90.) / 32.;
        let b = ((i * 41 % 191) as f64 - 95.) / 32.;
        let c = ((i * 71 % 199) as f64 - 99.) / 32.;
        let u = ((i * 127 % 211) as f64 + 0.5) / 211.;
        let eta = 0.2 + 0.45 * a - 0.25 * b - 0.19 * b * b + 0.31 * a * b;
        features.push(vec![a, b, c]);
        labels.push(f64::from(u < 1. / (1. + (-eta).exp())));
    }
    TrainingData {
        features,
        labels,
        weights: None,
        fold_ids: None,
        variable_names: vec!["a".into(), "b".into(), "c".into()],
    }
}

fn fit(
    data: &TrainingData,
    use_formula: bool,
    step: bool,
    criterion: &str,
) -> Result<Fitted, String> {
    let options = Parameters {
        glm_tuning: Some(GlmTuning {
            do_formula: use_formula,
            do_step_aic: step,
            metric_aic: criterion.into(),
            metric_eval: "TSS".into(),
        }),
        ..Default::default()
    };
    design::fit(
        "GLM",
        data,
        "binary",
        0.,
        0.025,
        &TreeOptions::default(),
        42,
        "quadratic",
        1,
        &[],
        &options,
    )
}

#[test]
fn step_from_intercept_matches_mass_and_distinguishes_the_biomod_bic() {
    let d = fixture();
    // MASS 7.3-55, direction=both, upper=bm_MakeFormula(..., "quadratic",1).
    for (criterion, k, terms, score, prediction) in [
        (
            "AIC",
            2.,
            vec!["I(b^2)", "b"],
            240.28889191254095,
            0.35218320647358853,
        ),
        (
            "BIC",
            3f64.ln(),
            vec!["I(b^2)", "b", "I(a^2)"],
            237.4078853646273,
            0.2679779160364909,
        ),
        (
            "BIC_n",
            180f64.ln(),
            vec![],
            248.2649741888529,
            0.40555555555564426,
        ),
    ] {
        let model = fit(&d, false, true, criterion).unwrap();
        let a = model.glm_selection().unwrap();
        assert_eq!(a.terms, terms);
        assert_eq!(a.k, k);
        assert_eq!(a.n_train, 180);
        assert_eq!(a.steps.len(), terms.len() + 1);
        assert!((a.steps.last().unwrap().criterion - score).abs() < 1e-6);
        assert!((model.predict(&d.features[0]) - prediction).abs() < 1e-6);
        let loaded: Fitted = serde_json::from_slice(&serde_json::to_vec(&model).unwrap()).unwrap();
        assert_eq!(loaded.glm_selection().unwrap().terms, terms);
        for x in &d.features {
            assert_eq!(loaded.predict(x), model.predict(x));
        }
    }
}

#[test]
fn formula_search_uses_glm_link_and_reports_failed_smooth_candidates() {
    let d = fixture();
    let m = fit(&d, true, true, "AIC").unwrap();
    let a = m.glm_selection().unwrap();
    assert_eq!(a.selected_type, "quadratic");
    assert_eq!(a.interaction_level, 2);
    assert_eq!(a.terms, ["I(b^2)", "b"]);
    assert_eq!(a.candidates.len(), 12);
    assert_eq!(a.candidates.iter().filter(|c| c.error.is_some()).count(), 3);
    assert!((a.candidates[5].score.unwrap() - 0.2003584688260145).abs() < 1e-12);
    let m = fit(&d, true, false, "AIC").unwrap();
    assert_eq!(m.glm_selection().unwrap().terms.len(), 10);
}

#[test]
fn invalid_criteria_and_conflicting_families_are_never_silently_accepted() {
    let d = fixture();
    assert!(fit(&d, false, false, "AIC").is_err());
    assert!(fit(&d, false, true, "BICp").is_err());
    let cfg = GlmTuning {
        do_step_aic: true,
        ..Default::default()
    };
    assert!(cfg.validate_for("ordinal", "simple").is_err());
    assert!(cfg.validate_for("binary", "s_smoother").is_err());
    assert!(serde_json::to_value(Parameters::default())
        .unwrap()
        .get("glm_tuning")
        .is_none());
}

#[test]
fn gaussian_interactions_need_main_effects_and_replay_the_r_path() {
    let mut data = fixture();
    for (i, row) in data.features.iter().enumerate() {
        data.labels[i] =
            8. + 0.9 * row[0] - 0.6 * row[1] + 0.3 * row[0] * row[1] + (1.3 * i as f64).sin();
    }
    let cfg = Parameters {
        glm_tuning: Some(GlmTuning {
            do_step_aic: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let model = design::fit(
        "GLM",
        &data,
        "abundance",
        0.,
        0.025,
        &TreeOptions::default(),
        42,
        "polynomial",
        1,
        &[],
        &cfg,
    )
    .unwrap();
    let audit = model.glm_selection().unwrap();
    let actions: Vec<_> = audit
        .steps
        .iter()
        .skip(1)
        .map(|s| s.change.as_str())
        .collect();
    assert_eq!(
        actions,
        ["+ a", "+ b", "+ a:b", "+ I(a^2)", "+ I(b^2)", "+ I(a^3)"]
    );
    assert!((audit.final_criterion - 281.9021188213512).abs() < 1e-8);
    assert!((model.predict(&data.features[0]) - 10.53973926578855).abs() < 1e-8);
}

#[test]
fn a_factor_is_a_single_selection_term_with_multiple_degrees_of_freedom() {
    let mut d = fixture();
    d.variable_names.push("cover".into());
    for (i, row) in d.features.iter_mut().enumerate() {
        row.push((i % 3 + 1) as f64);
        d.labels[i] = f64::from((i % 3 == 1) ^ (i % 7 == 0));
    }
    let config: Parameters = serde_json::from_value(
        serde_json::json!({"glm_tuning":{"do.stepAIC":true,"metric.AIC":"BIC_n"}}),
    )
    .unwrap();
    let m = design::fit(
        "GLM",
        &d,
        "binary",
        0.,
        0.025,
        &TreeOptions::default(),
        1,
        "simple",
        0,
        &["cover".into()],
        &config,
    )
    .unwrap();
    let selection = m.glm_selection().unwrap();
    assert_eq!(selection.steps[1].change, "+ cover");
    assert_eq!(selection.steps[1].rank, 3);
    let mut x = d.features[0].clone();
    x[3] = 999.;
    assert!(m.predict(&x).is_nan());
}

#[test]
fn aliased_candidates_are_recorded_and_expansion_is_bounded() {
    let mut d = fixture();
    for row in &mut d.features {
        row[1] = 1.;
    }
    let m = fit(&d, false, true, "AIC").unwrap();
    assert!(m
        .glm_selection()
        .unwrap()
        .rejected
        .iter()
        .any(|s| s.contains("SDMFLOW_GLM_ALIASED")));
    let mut large = fixture();
    large.variable_names = (0..32).map(|i| format!("x{i}")).collect();
    for row in &mut large.features {
        row.resize(32, 1.);
    }
    let err = fit(&large, false, true, "AIC").unwrap_err();
    assert!(err.contains("SDMFLOW_GLM_DESIGN_LIMIT"));
}
