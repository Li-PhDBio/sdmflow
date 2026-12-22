//! Model plugin trait: unified interface for all SDM algorithms.
//!
//! Each model implements `SdmModel` for training, prediction, and serialization.
//! The runner orchestrates training across CV folds and PA repetitions.

#![allow(dead_code, clippy::needless_range_loop)]

use serde::{Deserialize, Serialize};

// ── Training data ──────────────────────────────────────────────────────────────

/// Training dataset: features + labels + optional weights.
#[derive(Debug, Clone)]
pub struct TrainingData {
    /// Feature matrix: rows = samples, columns = variables.
    pub features: Vec<Vec<f64>>,
    /// Labels: 1.0 = presence, 0.0 = absence/background.
    pub labels: Vec<f64>,
    /// Optional sample weights (e.g., for weighted background points).
    pub weights: Option<Vec<f64>>,
    /// Variable names (for feature importance).
    pub variable_names: Vec<String>,
    /// Fold assignments for CV (if None, no CV).
    pub fold_ids: Option<Vec<u32>>,
}

impl TrainingData {
    pub fn n_samples(&self) -> usize {
        self.labels.len()
    }

    pub fn n_features(&self) -> usize {
        self.variable_names.len()
    }

    /// Get training set for a specific fold (all other folds).
    pub fn train_fold(&self, fold_id: u32) -> (Vec<Vec<f64>>, Vec<f64>, Option<Vec<f64>>) {
        match &self.fold_ids {
            Some(folds) => {
                let mut features = Vec::new();
                let mut labels = Vec::new();
                let mut weights = Vec::new();
                let has_weights = self.weights.is_some();

                for (i, &fid) in folds.iter().enumerate() {
                    if fid != fold_id {
                        features.push(self.features[i].clone());
                        labels.push(self.labels[i]);
                        if has_weights {
                            weights.push(self.weights.as_ref().unwrap()[i]);
                        }
                    }
                }

                (
                    features,
                    labels,
                    if has_weights { Some(weights) } else { None },
                )
            }
            None => (
                self.features.clone(),
                self.labels.clone(),
                self.weights.clone(),
            ),
        }
    }

    /// Get test set for a specific fold.
    pub fn test_fold(&self, fold_id: u32) -> (Vec<Vec<f64>>, Vec<f64>) {
        match &self.fold_ids {
            Some(folds) => {
                let mut features = Vec::new();
                let mut labels = Vec::new();

                for (i, &fid) in folds.iter().enumerate() {
                    if fid == fold_id {
                        features.push(self.features[i].clone());
                        labels.push(self.labels[i]);
                    }
                }

                (features, labels)
            }
            None => (self.features.clone(), self.labels.clone()),
        }
    }
}

// ── Prediction output ──────────────────────────────────────────────────────────

/// Model prediction output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prediction {
    /// Predicted probability of presence [0, 1].
    pub probability: Vec<f64>,
    /// Binary prediction (threshold applied).
    pub binary: Option<Vec<bool>>,
}

// ── Evaluation metrics ─────────────────────────────────────────────────────────

/// Evaluation metrics for a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalMetrics {
    pub auc: f64,
    pub tss: f64,
    pub kappa: f64,
    pub sensitivity: f64,
    pub specificity: f64,
    pub accuracy: f64,
    pub threshold: f64,
    /// Variable importance (variable_name → importance).
    pub variable_importance: Option<Vec<(String, f64)>>,
}

// ── Model trait ────────────────────────────────────────────────────────────────

/// Unified SDM model interface.
pub trait SdmModel: Send + Sync {
    /// Model name (e.g., "GLM", "RF", "MAXENT").
    fn name(&self) -> &str;

    /// Short description.
    fn description(&self) -> &str;

    /// Whether this model requires Java.
    fn requires_java(&self) -> bool {
        false
    }

    /// Whether this model supports GPU.
    fn supports_gpu(&self) -> bool {
        false
    }

    /// Train the model on the given data.
    fn train(&mut self, data: &TrainingData) -> Result<(), String>;

    /// Predict on new features. Returns probabilities.
    fn predict(&self, features: &[Vec<f64>]) -> Result<Prediction, String>;

    /// Get variable importance (if supported).
    fn variable_importance(&self) -> Option<Vec<(String, f64)>> {
        None
    }

    /// Serialize model to bytes.
    fn save(&self) -> Result<Vec<u8>, String>;

    /// Deserialize model from bytes.
    fn load(&mut self, data: &[u8]) -> Result<(), String>;

    /// Clone the model (for ensemble).
    fn clone_box(&self) -> Box<dyn SdmModel>;
}

// ── Model parameters ───────────────────────────────────────────────────────────

/// Parameters for model tuning.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelParams {
    pub model_name: String,
    pub params: serde_json::Value,
}

// ── Helper: compute evaluation metrics ─────────────────────────────────────────

/// Compute AUC, TSS, kappa, sensitivity, specificity from predictions.
pub fn compute_metrics(actual: &[f64], predicted: &[f64], threshold: f64) -> EvalMetrics {
    let n = actual.len();
    let mut tp = 0.0f64;
    let mut tn = 0.0f64;
    let mut fp = 0.0f64;
    let mut fn_count = 0.0f64;

    for i in 0..n {
        let pred_binary = predicted[i] >= threshold;
        let actual_binary = actual[i] >= 0.5;

        if pred_binary && actual_binary {
            tp += 1.0;
        } else if pred_binary && !actual_binary {
            fp += 1.0;
        } else if !pred_binary && actual_binary {
            fn_count += 1.0;
        } else {
            tn += 1.0;
        }
    }

    let sensitivity = if tp + fn_count > 0.0 {
        tp / (tp + fn_count)
    } else {
        0.0
    };
    let specificity = if tn + fp > 0.0 { tn / (tn + fp) } else { 0.0 };
    let accuracy = if n > 0 { (tp + tn) / n as f64 } else { 0.0 };

    // TSS = sensitivity + specificity - 1
    let tss = sensitivity + specificity - 1.0;

    // Kappa
    let expected =
        ((tp + fp) * (tp + fn_count) + (tn + fp) * (tn + fn_count)) / (n.max(1) as f64).powi(2);
    let kappa = if 1.0 - expected > 0.0 {
        (accuracy - expected) / (1.0 - expected)
    } else {
        0.0
    };

    // AUC (trapezoidal approximation, sorted by predicted)
    let auc = compute_auc(actual, predicted);

    EvalMetrics {
        auc,
        tss,
        kappa,
        sensitivity,
        specificity,
        accuracy,
        threshold,
        variable_importance: None,
    }
}

/// Compute AUC using Mann-Whitney U statistic.
fn compute_auc(actual: &[f64], predicted: &[f64]) -> f64 {
    let n = actual.len();
    if n == 0 {
        return 0.5;
    }

    let n_pos = actual.iter().filter(|&&v| v >= 0.5).count() as f64;
    let n_neg = n as f64 - n_pos;

    if n_pos == 0.0 || n_neg == 0.0 {
        return 0.5;
    }

    // Sort by predicted ascending (lowest first)
    let mut pairs: Vec<(f64, f64)> = actual
        .iter()
        .zip(predicted.iter())
        .map(|(&a, &p)| (a, p))
        .collect();
    pairs.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

    // Assign ranks (handle ties with average rank)
    let mut rank_sum = 0.0f64;
    let mut i = 0;
    while i < n {
        let j = i;
        while i < n - 1 && pairs[i].1 == pairs[i + 1].1 {
            i += 1;
        }
        let avg_rank = (j + i) as f64 / 2.0 + 1.0;
        for k in j..=i {
            if pairs[k].0 >= 0.5 {
                rank_sum += avg_rank;
            }
        }
        i += 1;
    }

    // AUC = (R - n_pos*(n_pos+1)/2) / (n_pos * n_neg)
    let auc = (rank_sum - n_pos * (n_pos + 1.0) / 2.0) / (n_pos * n_neg);
    auc.clamp(0.0, 1.0)
}

/// Find optimal threshold maximizing TSS.
pub fn find_optimal_threshold(actual: &[f64], predicted: &[f64]) -> f64 {
    let mut best_tss = -1.0;
    let mut best_threshold = 0.5;

    for t in (0..100).map(|i| i as f64 / 100.0) {
        let metrics = compute_metrics(actual, predicted, t);
        if metrics.tss > best_tss {
            best_tss = metrics.tss;
            best_threshold = t;
        }
    }

    best_threshold
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_metrics_perfect() {
        let actual = vec![1.0, 1.0, 1.0, 0.0, 0.0, 0.0];
        let predicted = vec![0.9, 0.8, 0.7, 0.1, 0.2, 0.3];
        let metrics = compute_metrics(&actual, &predicted, 0.5);
        assert!(metrics.auc > 0.99);
        assert!(metrics.tss > 0.99);
        assert!(metrics.sensitivity > 0.99);
        assert!(metrics.specificity > 0.99);
    }

    #[test]
    fn test_compute_metrics_random() {
        let actual = vec![1.0, 0.0, 1.0, 0.0, 1.0, 0.0];
        let predicted = vec![0.5, 0.5, 0.5, 0.5, 0.5, 0.5];
        let metrics = compute_metrics(&actual, &predicted, 0.5);
        // Random predictions should give AUC around 0.5
        assert!(metrics.auc >= 0.4 && metrics.auc <= 0.6);
    }

    #[test]
    fn test_compute_auc() {
        let actual = vec![1.0, 1.0, 0.0, 0.0];
        let predicted = vec![0.9, 0.8, 0.2, 0.1];
        let auc = compute_auc(&actual, &predicted);
        assert!(auc > 0.99);
    }

    #[test]
    fn test_find_optimal_threshold() {
        let actual = vec![1.0, 1.0, 1.0, 0.0, 0.0, 0.0];
        let predicted = vec![0.9, 0.8, 0.7, 0.1, 0.2, 0.3];
        let t = find_optimal_threshold(&actual, &predicted);
        assert!(t >= 0.3 && t <= 0.8);
    }

    #[test]
    fn test_training_data_fold_split() {
        let data = TrainingData {
            features: vec![
                vec![1.0, 2.0],
                vec![3.0, 4.0],
                vec![5.0, 6.0],
                vec![7.0, 8.0],
            ],
            labels: vec![1.0, 0.0, 1.0, 0.0],
            weights: None,
            variable_names: vec!["a".to_string(), "b".to_string()],
            fold_ids: Some(vec![0, 0, 1, 1]),
        };

        let (train_f, train_l, _) = data.train_fold(0);
        assert_eq!(train_f.len(), 2);
        assert_eq!(train_l, vec![1.0, 0.0]);

        let (test_f, test_l) = data.test_fold(0);
        assert_eq!(test_f.len(), 2);
        assert_eq!(test_l, vec![1.0, 0.0]);
    }
}

#[test]
fn kappa_known_cases() {
    let y = [1., 1., 0., 0.];
    for (p, expected) in [(y, 1.), ([0., 0., 1., 1.], -1.), ([1., 0., 1., 0.], 0.)] {
        assert!((compute_metrics(&y, &p, 0.5).kappa - expected).abs() < 1e-12);
    }
}
