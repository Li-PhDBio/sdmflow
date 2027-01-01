//! Formula scoring and hierarchical bidirectional selection.
use super::{
    fit::{Estimate, Fitter, Mode},
    matrix::{Group, Scope},
    Candidate, GlmSelection, Result, Step,
};
use crate::{
    biomod_stats, evaluation,
    model_trait::{compute_metrics, TrainingData},
};

fn score(d: &TrainingData, model: &Estimate, metric: &str) -> Result<f64> {
    let (y, eta) = (&d.labels, &model.eta);
    // predict.glm defaults to the link scale in bm_Tuning, also for Poisson.
    match metric {
        "TSS" => biomod_stats::glm_link_tss(y, eta),
        "AUCroc" => Ok(compute_metrics(y, eta, 0.).auc),
        "RMSE" | "Rsquared" => evaluation::numeric(y, eta, 0)?[metric]
            .ok_or_else(|| "SDMFLOW_GLM_FORMULA_SCORE".into()),
        _ => Err("SDMFLOW_GLM_METRIC".into()),
    }
}

pub(super) fn formula(
    d: &TrainingData,
    factors: &[String],
    fitter: &mut Fitter<'_>,
    audit: &mut GlmSelection,
) -> Result<()> {
    let mut best = None;
    let max_order = 3.min(d.n_features() - 1);
    for kind in ["simple", "quadratic", "polynomial", "s_smoother"] {
        for order in 0..=max_order {
            let mut trial = Candidate {
                formula_type: kind.into(),
                interaction_level: order,
                score: None,
                error: None,
            };
            let result = try_formula(d, factors, fitter, kind, order, &audit.metric_eval);
            match result {
                Ok(value) if value.is_finite() => {
                    trial.score = Some(value);
                    let merit = if audit.metric_eval == "RMSE" {
                        -value
                    } else {
                        value
                    };
                    if best.is_none_or(|x| merit > x) {
                        best = Some(merit);
                        audit.selected_type = kind.into();
                        audit.interaction_level = order;
                    }
                }
                Err(e) if e.starts_with("SDMFLOW_GLM_WORK_LIMIT") => return Err(e),
                Err(e) => trial.error = Some(e),
                _ => trial.error = Some("SDMFLOW_GLM_FORMULA_SCORE".into()),
            }
            audit.candidates.push(trial);
        }
    }
    if best.is_none() {
        let reason = audit
            .candidates
            .iter()
            .filter_map(|v| v.error.as_ref())
            .next()
            .map_or("", String::as_str);
        return Err(format!(
            "SDMFLOW_GLM_NO_FORMULA: 所有公式均失败，首个原因 {reason}"
        ));
    }
    Ok(())
}

fn try_formula(
    d: &TrainingData,
    factors: &[String],
    fitter: &mut Fitter<'_>,
    kind: &str,
    order: usize,
    metric: &str,
) -> Result<f64> {
    if kind == "s_smoother" && d.n_features() != factors.len() {
        return Err("SDMFLOW_GLM_SMOOTHER: stats::glm 不支持 s() 产生的平滑项".into());
    }
    let scope = Scope::build(d, kind, order, factors)?;
    let ids: Vec<_> = (0..scope.groups.len()).collect();
    let model = fitter.fit(&scope, &ids, Mode::Formula)?;
    score(d, &model, metric)
}

// As in stats::factor.scope, an interaction needs all smaller terms in
// its scope. I(x^2) is one independent atom, not an interaction with x.
fn nested(small: &Group, big: &Group) -> bool {
    small.atoms.len() < big.atoms.len() && small.atoms.iter().all(|i| big.atoms.contains(i))
}

fn moves(scope: &Scope, selected: &[usize]) -> Vec<(usize, bool)> {
    let mut moves = vec![];
    for &i in selected {
        if !selected
            .iter()
            .any(|&j| nested(&scope.groups[i], &scope.groups[j]))
        {
            moves.push((i, false));
        }
    }
    let omitted: Vec<_> = (0..scope.groups.len())
        .filter(|i| !selected.contains(i))
        .collect();
    for &j in &omitted {
        if !omitted
            .iter()
            .any(|&i| nested(&scope.groups[i], &scope.groups[j]))
        {
            moves.push((j, true));
        }
    }
    moves
}

fn propose(scope: &Scope, selected: &[usize], term: usize, add: bool) -> Vec<usize> {
    let mut ids = selected.to_vec();
    if add {
        ids.push(term);
        ids.sort_by_key(|&i| scope.groups[i].atoms.len());
    } else {
        ids.retain(|&i| i != term);
    }
    ids
}

pub(super) fn step(
    scope: &Scope,
    fitter: &mut Fitter<'_>,
    audit: &mut GlmSelection,
) -> Result<Vec<usize>> {
    let mut selected = vec![];
    let mut model = fitter.fit(scope, &selected, Mode::Step)?;
    let mut change = "(intercept)".to_string();
    for _ in 0..=scope.groups.len() * 2 + 1 {
        let marker = Step {
            change,
            rank: model.beta.len(),
            deviance: model.deviance,
            criterion: fitter.criterion(&model, audit.k)?,
        };
        audit.steps.push(marker);
        let mut best = fitter.objective(&model, audit.k);
        let mut next = None;
        for (j, add) in moves(scope, &selected) {
            let ids = propose(scope, &selected, j, add);
            let action = format!("{} {}", if add { "+" } else { "-" }, scope.groups[j].name);
            match fitter.fit(scope, &ids, Mode::Fit) {
                Ok(trial) => {
                    let value = fitter.objective(&trial, audit.k);
                    if value < best {
                        best = value;
                        next = Some((ids, action));
                    }
                }
                Err(e) if e.starts_with("SDMFLOW_GLM_WORK_LIMIT") => return Err(e),
                Err(e) => audit
                    .rejected
                    .push(format!("{} {action}: {e}", audit.steps.len())),
            }
        }
        let Some((ids, action)) = next else {
            return Ok(selected);
        };
        model = fitter.fit(scope, &ids, Mode::Step)?;
        selected = ids;
        change = action;
        if fitter.criterion(&model, audit.k)? >= audit.steps.last().unwrap().criterion + 1e-7 {
            audit
                .warnings
                .push("按 extractAIC 复核后准则未改善，逐步选择停止。".into());
            audit.steps.push(Step {
                change,
                rank: model.beta.len(),
                deviance: model.deviance,
                criterion: fitter.criterion(&model, audit.k)?,
            });
            return Ok(selected);
        }
    }
    Err("SDMFLOW_GLM_STEPS: 逐步选择未稳定".into())
}
