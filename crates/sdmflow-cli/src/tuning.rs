//! Hyperparameter tuning: grid search, random search on training subsets.
//!
//! Workflow:
//! 1. Sample a subset of training data for fast evaluation
//! 2. Run model with different parameter combinations across CV folds
//! 3. Output structured results (JSON) for agent analysis
//! 4. Agent recommends optimal parameters

#![allow(dead_code)]

use crate::model_trait::*;
use serde::{Deserialize, Serialize};

// ── Parameter space definitions ────────────────────────────────────────────────

/// A single hyperparameter with its search range.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpec {
    pub name: String,
    pub param_type: ParamType,
    pub default: serde_json::Value,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ParamType {
    Float { min: f64, max: f64, log_scale: bool },
    Int { min: i64, max: i64 },
    Categorical { choices: Vec<serde_json::Value> },
}

/// Parameter space for a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpace {
    pub model_name: String,
    pub params: Vec<ParamSpec>,
}

// ── Predefined parameter spaces ───────────────────────────────────────────────

/// GLM parameter space.
pub fn glm_param_space() -> ParamSpace {
    ParamSpace {
        model_name: "GLM".to_string(),
        params: vec![ParamSpec {
            name: "alpha".to_string(),
            param_type: ParamType::Float {
                min: 0.0001,
                max: 1.0,
                log_scale: true,
            },
            default: serde_json::json!(0.001),
            description: "L2 regularization strength".to_string(),
        }],
    }
}

/// CTA parameter space.
pub fn cta_param_space() -> ParamSpace {
    ParamSpace {
        model_name: "CTA".to_string(),
        params: vec![
            ParamSpec {
                name: "max_depth".to_string(),
                param_type: ParamType::Int { min: 2, max: 30 },
                default: serde_json::json!(10),
                description: "Maximum tree depth".to_string(),
            },
            ParamSpec {
                name: "min_samples_split".to_string(),
                param_type: ParamType::Int { min: 2, max: 50 },
                default: serde_json::json!(5),
                description: "Minimum samples to split a node".to_string(),
            },
            ParamSpec {
                name: "min_samples_leaf".to_string(),
                param_type: ParamType::Int { min: 1, max: 20 },
                default: serde_json::json!(2),
                description: "Minimum samples in a leaf".to_string(),
            },
        ],
    }
}

/// RF parameter space.
pub fn rf_param_space() -> ParamSpace {
    ParamSpace {
        model_name: "RF".to_string(),
        params: vec![
            ParamSpec {
                name: "n_trees".to_string(),
                param_type: ParamType::Int {
                    min: 100,
                    max: 2000,
                },
                default: serde_json::json!(500),
                description: "Number of trees".to_string(),
            },
            ParamSpec {
                name: "max_depth".to_string(),
                param_type: ParamType::Int { min: 5, max: 50 },
                default: serde_json::json!(15),
                description: "Maximum tree depth".to_string(),
            },
            ParamSpec {
                name: "min_samples_split".to_string(),
                param_type: ParamType::Int { min: 2, max: 50 },
                default: serde_json::json!(5),
                description: "Minimum samples to split".to_string(),
            },
            ParamSpec {
                name: "min_samples_leaf".to_string(),
                param_type: ParamType::Int { min: 1, max: 20 },
                default: serde_json::json!(2),
                description: "Minimum samples per leaf".to_string(),
            },
        ],
    }
}

/// Get all parameter spaces.
pub fn all_param_spaces() -> Vec<ParamSpace> {
    vec![glm_param_space(), cta_param_space(), rf_param_space()]
}

// ── Parameter combination ──────────────────────────────────────────────────────

/// A single parameter combination to evaluate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamCombination {
    pub params: serde_json::Value,
    pub source: String, // "default", "grid", "random", "agent"
}

// ── Tuning result ──────────────────────────────────────────────────────────────

/// Result of evaluating one parameter combination.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneResult {
    pub params: serde_json::Value,
    pub mean_auc: f64,
    pub mean_tss: f64,
    pub std_auc: f64,
    pub std_tss: f64,
    pub fold_aucs: Vec<f64>,
    pub fold_tsss: Vec<f64>,
    pub train_time_ms: u64,
    pub source: String,
}

/// Full tuning report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneReport {
    pub model_name: String,
    pub n_combinations: usize,
    pub subset_size: usize,
    pub k_folds: u32,
    pub results: Vec<TuneResult>,
    pub best_params: serde_json::Value,
    pub best_auc: f64,
    pub best_tss: f64,
    pub recommendation: String,
}

// ── Tuning execution ───────────────────────────────────────────────────────────

/// Sample a stratified subset of training data.
pub fn sample_subset(data: &TrainingData, fraction: f64, seed: u64) -> TrainingData {
    let n = data.n_samples();
    let subset_n = ((n as f64) * fraction).ceil().max(10.0) as usize;

    let mut rng = seed.max(1);
    let mut indices: Vec<usize> = (0..n).collect();

    // Fisher-Yates shuffle
    for i in (1..n).rev() {
        let j = (xorshift_u64(&mut rng) as usize) % (i + 1);
        indices.swap(i, j);
    }
    indices.truncate(subset_n);

    let features: Vec<Vec<f64>> = indices.iter().map(|&i| data.features[i].clone()).collect();
    let labels: Vec<f64> = indices.iter().map(|&i| data.labels[i]).collect();
    let weights = data
        .weights
        .as_ref()
        .map(|w| indices.iter().map(|&i| w[i]).collect());
    let fold_ids = data
        .fold_ids
        .as_ref()
        .map(|f| indices.iter().map(|&i| f[i]).collect());

    TrainingData {
        features,
        labels,
        weights,
        variable_names: data.variable_names.clone(),
        fold_ids,
    }
}

/// Generate grid search combinations for a parameter space.
pub fn grid_search_combinations(space: &ParamSpace, max_per_param: usize) -> Vec<ParamCombination> {
    let mut combos = vec![serde_json::json!({})];

    for spec in &space.params {
        let values = match &spec.param_type {
            ParamType::Float {
                min,
                max,
                log_scale,
            } => {
                let n = max_per_param.min(5);
                let mut vals = Vec::new();
                for i in 0..n {
                    let t = i as f64 / (n - 1).max(1) as f64;
                    let v = if *log_scale {
                        min.ln() + t * (max.ln() - min.ln())
                    } else {
                        min + t * (max - min)
                    };
                    vals.push(serde_json::json!(v));
                }
                vals
            }
            ParamType::Int { min, max } => {
                let n = max_per_param.min((*max - *min + 1) as usize);
                let step = ((*max - *min) as f64 / (n - 1).max(1) as f64).ceil() as i64;
                (0..n)
                    .map(|i| serde_json::json!(min + i as i64 * step))
                    .collect()
            }
            ParamType::Categorical { choices } => choices.clone(),
        };

        let mut new_combos = Vec::new();
        for combo in &combos {
            for val in &values {
                let mut c = combo.clone();
                c[&spec.name] = val.clone();
                new_combos.push(c);
            }
        }
        combos = new_combos;
    }

    combos
        .into_iter()
        .map(|params| ParamCombination {
            params,
            source: "grid".to_string(),
        })
        .collect()
}

/// Generate random search combinations.
pub fn random_search_combinations(
    space: &ParamSpace,
    n_combinations: usize,
    seed: u64,
) -> Vec<ParamCombination> {
    let mut rng = seed.max(1);
    let mut combos = Vec::new();

    for _ in 0..n_combinations {
        let mut params = serde_json::json!({});

        for spec in &space.params {
            let val = match &spec.param_type {
                ParamType::Float {
                    min,
                    max,
                    log_scale,
                } => {
                    let t = xorshift_double(&mut rng);
                    let v = if *log_scale {
                        (min.ln() + t * (max.ln() - min.ln())).exp()
                    } else {
                        min + t * (max - min)
                    };
                    serde_json::json!(v)
                }
                ParamType::Int { min, max } => {
                    let range = (max - min + 1) as u64;
                    let v = min + (xorshift_u64(&mut rng) % range) as i64;
                    serde_json::json!(v)
                }
                ParamType::Categorical { choices } => {
                    let idx = (xorshift_u64(&mut rng) as usize) % choices.len();
                    choices[idx].clone()
                }
            };
            params[&spec.name] = val;
        }

        combos.push(ParamCombination {
            params,
            source: "random".to_string(),
        });
    }

    combos
}

// ── Output for agent analysis ──────────────────────────────────────────────────

/// Generate a structured tuning report that Claude Code can analyze.
pub fn format_for_agent(report: &TuneReport) -> String {
    let mut output = String::new();

    output.push_str(&format!(
        "# Hyperparameter Tuning Report: {}\n\n",
        report.model_name
    ));
    output.push_str(&format!("Subset size: {} samples\n", report.subset_size));
    output.push_str(&format!("CV folds: {}\n", report.k_folds));
    output.push_str(&format!(
        "Combinations tested: {}\n\n",
        report.n_combinations
    ));

    output.push_str("## Results (sorted by AUC)\n\n");
    output.push_str("| Rank | AUC | TSS | Std AUC | Params |\n");
    output.push_str("|------|-----|-----|---------|--------|\n");

    let mut sorted = report.results.clone();
    sorted.sort_by(|a, b| {
        b.mean_auc
            .partial_cmp(&a.mean_auc)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    for (i, r) in sorted.iter().enumerate().take(10) {
        output.push_str(&format!(
            "| {} | {:.4} | {:.4} | {:.4} | {} |\n",
            i + 1,
            r.mean_auc,
            r.mean_tss,
            r.std_auc,
            serde_json::to_string(&r.params).unwrap_or_default()
        ));
    }

    output.push_str("\n## Best Parameters\n");
    output.push_str(&format!(
        "AUC: {:.4}, TSS: {:.4}\n",
        report.best_auc, report.best_tss
    ));
    output.push_str(&format!(
        "```json\n{}\n```\n",
        serde_json::to_string_pretty(&report.best_params).unwrap_or_default()
    ));

    output.push_str(&format!("\n## Recommendation\n{}\n", report.recommendation));

    output
}

// ── Helpers ────────────────────────────────────────────────────────────────────

fn xorshift_u64(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn xorshift_double(state: &mut u64) -> f64 {
    (xorshift_u64(state) >> 11) as f64 / ((1u64 << 53) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glm_param_space() {
        let space = glm_param_space();
        assert_eq!(space.model_name, "GLM");
        assert_eq!(space.params.len(), 1);
        assert_eq!(space.params[0].name, "alpha");
    }

    #[test]
    fn test_cta_param_space() {
        let space = cta_param_space();
        assert_eq!(space.model_name, "CTA");
        assert_eq!(space.params.len(), 3);
    }

    #[test]
    fn test_rf_param_space() {
        let space = rf_param_space();
        assert_eq!(space.model_name, "RF");
        assert_eq!(space.params.len(), 4);
    }

    #[test]
    fn test_grid_search_combinations() {
        let space = glm_param_space();
        let combos = grid_search_combinations(&space, 3);
        assert_eq!(combos.len(), 3);
        assert_eq!(combos[0].source, "grid");
    }

    #[test]
    fn test_random_search_combinations() {
        let space = rf_param_space();
        let combos = random_search_combinations(&space, 10, 42);
        assert_eq!(combos.len(), 10);
        assert_eq!(combos[0].source, "random");

        // Each combo should have all params
        for c in &combos {
            assert!(c.params.get("n_trees").is_some());
            assert!(c.params.get("max_depth").is_some());
        }
    }

    #[test]
    fn test_sample_subset() {
        let data = TrainingData {
            features: (0..100).map(|i| vec![i as f64]).collect(),
            labels: (0..100).map(|i| if i < 50 { 1.0 } else { 0.0 }).collect(),
            weights: None,
            variable_names: vec!["x".to_string()],
            fold_ids: None,
        };

        let subset = sample_subset(&data, 0.2, 42);
        assert!(subset.n_samples() <= 25); // 20% of 100
        assert!(subset.n_samples() >= 10); // minimum
        assert_eq!(subset.n_features(), 1);
    }

    #[test]
    fn test_grid_cta_combinations() {
        let space = cta_param_space();
        let combos = grid_search_combinations(&space, 3);
        // 3 params × 3 values each = 27 combinations
        assert_eq!(combos.len(), 27);
    }

    #[test]
    fn test_format_for_agent() {
        let report = TuneReport {
            model_name: "GLM".to_string(),
            n_combinations: 3,
            subset_size: 100,
            k_folds: 5,
            results: vec![TuneResult {
                params: serde_json::json!({"alpha": 0.001}),
                mean_auc: 0.85,
                mean_tss: 0.6,
                std_auc: 0.03,
                std_tss: 0.05,
                fold_aucs: vec![0.84, 0.86],
                fold_tsss: vec![0.58, 0.62],
                train_time_ms: 50,
                source: "grid".to_string(),
            }],
            best_params: serde_json::json!({"alpha": 0.001}),
            best_auc: 0.85,
            best_tss: 0.6,
            recommendation: "Use alpha=0.001".to_string(),
        };

        let output = format_for_agent(&report);
        assert!(output.contains("GLM"));
        assert!(output.contains("0.85"));
        assert!(output.contains("Best Parameters"));
    }

    #[test]
    fn test_param_combination_serialization() {
        let combo = ParamCombination {
            params: serde_json::json!({"alpha": 0.01, "max_depth": 10}),
            source: "random".to_string(),
        };
        let json = serde_json::to_string(&combo).unwrap();
        assert!(json.contains("alpha"));
        assert!(json.contains("max_depth"));
    }
}
