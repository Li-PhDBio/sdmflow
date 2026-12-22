//! Model runner: orchestrate training across CV folds with PA repetitions.
//!
//! For each CV fold × PA repetition:
//! 1. Generate background points (PA)
//! 2. Train model on training fold
//! 3. Predict on test fold
//! 4. Compute evaluation metrics
//! 5. Checkpoint progress

#![allow(
    dead_code,
    unused_variables,
    unused_imports,
    clippy::needless_range_loop
)]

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
