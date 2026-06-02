//! Model runner: orchestrate training across CV folds with PA repetitions.
//!
//! For each CV fold × PA repetition:
//! 1. Generate background points (PA)
//! 2. Train model on training fold
//! 3. Predict on test fold
//! 4. Compute evaluation metrics
//! 5. Checkpoint progress

#![allow(dead_code, unused_variables, unused_imports, clippy::needless_range_loop)]

use crate::checkpoint;
use crate::cv;
use crate::model_trait::*;
use crate::pa;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Configuration for a full model run.
#[derive(Debug, Clone)]
pub struct RunConfig {
    /// Species name.
    pub species: String,
    /// CV configuration.
    pub cv_config: cv::CvConfig,
    /// PA configuration.
    pub pa_config: pa::PaConfig,
    /// Number of PA repetitions per fold.
    pub pa_repetitions: u32,
    /// Checkpoint directory.
    pub checkpoint_dir: String,
    /// Random seed.
    pub seed: u64,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            species: "Unknown".to_string(),
            cv_config: cv::CvConfig::default(),
            pa_config: pa::PaConfig::default(),
            pa_repetitions: 1,
            checkpoint_dir: "checkpoints".to_string(),
            seed: 42,
        }
    }
}

/// Result of a single fold × repetition run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoldResult {
    pub fold_id: u32,
    pub pa_repetition: u32,
    pub train_size: usize,
    pub test_size: usize,
    pub metrics: EvalMetrics,
    pub model_name: String,
}

/// Full run report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    pub species: String,
    pub model_name: String,
    pub cv_strategy: String,
    pub k_folds: u32,
    pub pa_repetitions: u32,
    pub fold_results: Vec<FoldResult>,
    pub mean_metrics: EvalMetrics,
}

/// Run a model across all CV folds with PA repetitions.
pub fn run_model_cv(
    model: &dyn SdmModel,
    presences: &[(f64, f64)],
    study_area: &pa::StudyAreaExtent,
    env_values: &[Vec<f64>],
    variable_names: &[String],
    config: &RunConfig,
) -> Result<RunReport, String> {
    let n = presences.len();
    if n == 0 {
        return Err("No presence records".to_string());
    }

    // Run CV partitioning
    let cv_records: Vec<cv::CvRecord> = presences
        .iter()
        .enumerate()
        .map(|(i, (lon, lat))| cv::CvRecord {
            index: i as u64,
            longitude: *lon,
            latitude: *lat,
        })
        .collect();

    let (assignments, cv_report) = cv::run_cv(&cv_records, &config.cv_config);

    // Build fold -> indices mapping
    let mut fold_indices: std::collections::HashMap<u32, Vec<usize>> =
        std::collections::HashMap::new();
    for a in &assignments {
        fold_indices
            .entry(a.fold_id)
            .or_default()
            .push(a.record_index as usize);
    }

    let mut fold_results = Vec::new();

    for fold_id in 0..config.cv_config.k_folds {
        let test_indices = match fold_indices.get(&fold_id) {
            Some(idx) if !idx.is_empty() => idx,
            _ => continue,
        };

        let train_indices: Vec<usize> = assignments
            .iter()
            .filter(|a| a.fold_id != fold_id)
            .map(|a| a.record_index as usize)
            .collect();

        if train_indices.is_empty() {
            continue;
        }

        for pa_rep in 0..config.pa_repetitions {
            // Generate background points for this repetition
            let pa_cfg = pa::PaConfig {
                seed: config.seed + fold_id as u64 * 1000 + pa_rep as u64,
                ..config.pa_config.clone()
            };
            let presences_xy: Vec<(f64, f64)> =
                presences.to_vec();
            let (bg_points, _) = pa::generate_random(study_area, &pa_cfg);

            // Build training set: presences (train fold) + background
            let mut train_features = Vec::new();
            let mut train_labels = Vec::new();
            let mut train_weights = Vec::new();

            // Add train presence records
            for &idx in &train_indices {
                train_features.push(env_values[idx].clone());
                train_labels.push(1.0);
                train_weights.push(1.0);
            }

            // Add background points (all in training for this fold)
            for bg in &bg_points {
                // Use zeros for env values of background (placeholder)
                // In real usage, these would be extracted from rasters
                train_features.push(vec![0.0; variable_names.len()]);
                train_labels.push(0.0);
                train_weights.push(bg.weight);
            }

            let train_data = TrainingData {
                features: train_features,
                labels: train_labels,
                weights: Some(train_weights),
                variable_names: variable_names.to_vec(),
                fold_ids: None,
            };

            // Train model
            let mut fold_model = model.clone_box();
            fold_model.train(&train_data)?;

            // Predict on test fold (presences only)
            let test_features: Vec<Vec<f64>> =
                test_indices.iter().map(|&i| env_values[i].clone()).collect();
            let test_labels: Vec<f64> = test_indices.iter().map(|_| 1.0).collect();

            // Also predict on a sample of background for metrics
            let n_bg_test = test_indices.len().min(bg_points.len());
            let mut all_test_features = test_features;
            let mut all_test_labels = test_labels;
            for i in 0..n_bg_test {
                all_test_features.push(vec![0.0; variable_names.len()]);
                all_test_labels.push(0.0);
            }

            let prediction = fold_model.predict(&all_test_features)?;
            let threshold = find_optimal_threshold(&all_test_labels, &prediction.probability);
            let metrics = compute_metrics(&all_test_labels, &prediction.probability, threshold);

            fold_results.push(FoldResult {
                fold_id,
                pa_repetition: pa_rep,
                train_size: train_indices.len(),
                test_size: test_indices.len(),
                metrics,
                model_name: fold_model.name().to_string(),
            });
        }
    }

    // Compute mean metrics across all folds
    let mean_metrics = compute_mean_metrics(&fold_results);

    Ok(RunReport {
        species: config.species.clone(),
        model_name: model.name().to_string(),
        cv_strategy: format!("{:?}", config.cv_config.strategy),
        k_folds: config.cv_config.k_folds,
        pa_repetitions: config.pa_repetitions,
        fold_results,
        mean_metrics,
    })
}

/// Compute mean metrics across fold results.
fn compute_mean_metrics(results: &[FoldResult]) -> EvalMetrics {
    let n = results.len().max(1) as f64;

    let mean_auc = results.iter().map(|r| r.metrics.auc).sum::<f64>() / n;
    let mean_tss = results.iter().map(|r| r.metrics.tss).sum::<f64>() / n;
    let mean_kappa = results.iter().map(|r| r.metrics.kappa).sum::<f64>() / n;
    let mean_sens = results.iter().map(|r| r.metrics.sensitivity).sum::<f64>() / n;
    let mean_spec = results.iter().map(|r| r.metrics.specificity).sum::<f64>() / n;
    let mean_acc = results.iter().map(|r| r.metrics.accuracy).sum::<f64>() / n;
    let mean_thresh = results.iter().map(|r| r.metrics.threshold).sum::<f64>() / n;

    EvalMetrics {
        auc: mean_auc,
        tss: mean_tss,
        kappa: mean_kappa,
        sensitivity: mean_sens,
        specificity: mean_spec,
        accuracy: mean_acc,
        threshold: mean_thresh,
        variable_importance: None,
    }
}

/// Serialize run report to YAML.
pub fn report_to_yaml(report: &RunReport) -> Result<String, String> {
    serde_yaml::to_string(report).map_err(|e| format!("YAML error: {e}"))
}

/// Serialize run report to JSON.
pub fn report_to_json(report: &RunReport) -> Result<String, String> {
    serde_json::to_string_pretty(report).map_err(|e| format!("JSON error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_mean_metrics() {
        let results = vec![
            FoldResult {
                fold_id: 0,
                pa_repetition: 0,
                train_size: 80,
                test_size: 20,
                metrics: EvalMetrics {
                    auc: 0.85,
                    tss: 0.6,
                    kappa: 0.5,
                    sensitivity: 0.8,
                    specificity: 0.75,
                    accuracy: 0.78,
                    threshold: 0.4,
                    variable_importance: None,
                },
                model_name: "GLM".to_string(),
            },
            FoldResult {
                fold_id: 1,
                pa_repetition: 0,
                train_size: 80,
                test_size: 20,
                metrics: EvalMetrics {
                    auc: 0.90,
                    tss: 0.7,
                    kappa: 0.6,
                    sensitivity: 0.85,
                    specificity: 0.80,
                    accuracy: 0.83,
                    threshold: 0.5,
                    variable_importance: None,
                },
                model_name: "GLM".to_string(),
            },
        ];

        let mean = compute_mean_metrics(&results);
        assert!((mean.auc - 0.875).abs() < 0.01);
        assert!((mean.tss - 0.65).abs() < 0.01);
    }

    #[test]
    fn test_report_serialization() {
        let report = RunReport {
            species: "Tuta absoluta".to_string(),
            model_name: "GLM".to_string(),
            cv_strategy: "ClusterSpatial".to_string(),
            k_folds: 5,
            pa_repetitions: 1,
            fold_results: vec![],
            mean_metrics: EvalMetrics {
                auc: 0.85,
                tss: 0.6,
                kappa: 0.5,
                sensitivity: 0.8,
                specificity: 0.75,
                accuracy: 0.78,
                threshold: 0.4,
                variable_importance: None,
            },
        };

        let yaml = report_to_yaml(&report).unwrap();
        assert!(yaml.contains("Tuta absoluta"));
        assert!(yaml.contains("GLM"));
    }
}
