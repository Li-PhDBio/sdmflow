//! Ensemble methods: 8 modes for combining multiple model predictions.
//!
//! biomod2 ensemble modes:
//! - EMmean:  mean of probabilities
//! - EMmedian: median of probabilities
//! - EMwmean: weighted mean (by evaluation metric)
//! - EMca:   committee averaging (binary vote)
//! - EMcv:   coefficient of variation
//! - EMci:   confidence interval
//! - EMmode: mode of binary predictions
//! - EMfreq: frequency of binary predictions

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// Ensemble method type.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[allow(clippy::enum_variant_names)]
pub enum EnsembleMethod {
    /// Mean of predicted probabilities.
    EMmean,
    /// Median of predicted probabilities.
    EMmedian,
    /// Weighted mean (weights from evaluation metrics, e.g., TSS).
    EMwmean,
    /// Committee averaging: binary vote, threshold applied per model.
    EMca,
    /// Coefficient of variation: std / mean (uncertainty measure).
    EMcv,
    /// Confidence interval width (95% CI).
    EMci,
    /// Mode of binary predictions (majority vote).
    EMmode,
    /// Frequency of positive binary predictions (proportion of models agreeing on presence).
    EMfreq,
}

/// Configuration for ensemble.
#[derive(Debug, Clone)]
pub struct EnsembleConfig {
    pub method: EnsembleMethod,
    /// Threshold for binarizing individual model predictions.
    pub threshold: f64,
    /// Weights for EMwmean (one per model). If None, equal weights.
    pub weights: Option<Vec<f64>>,
}

impl Default for EnsembleConfig {
    fn default() -> Self {
        Self {
            method: EnsembleMethod::EMmean,
            threshold: 0.5,
            weights: None,
        }
    }
}

/// Result of ensemble prediction.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnsembleResult {
    /// Ensemble probability.
    pub probability: Vec<f64>,
    /// Binary prediction (threshold applied on ensemble probability).
    pub binary: Vec<bool>,
    /// Uncertainty measure (CV or CI width, if applicable).
    pub uncertainty: Option<Vec<f64>>,
    /// Per-model binary predictions (for EMca, EMmode, EMfreq).
    pub model_binaries: Option<Vec<Vec<bool>>>,
}

/// Apply ensemble method to a matrix of model predictions.
/// `predictions`: rows = samples, columns = models (each cell is probability).
pub fn ensemble_predict(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    let n_samples = predictions.len();
    let n_models = if n_samples > 0 {
        predictions[0].len()
    } else {
        0
    };

    if n_samples == 0 || n_models == 0 {
        return EnsembleResult {
            probability: vec![],
            binary: vec![],
            uncertainty: None,
            model_binaries: None,
        };
    }

    match config.method {
        EnsembleMethod::EMmean => ensemble_mean(predictions, config),
        EnsembleMethod::EMmedian => ensemble_median(predictions, config),
        EnsembleMethod::EMwmean => ensemble_wmean(predictions, config),
        EnsembleMethod::EMca => ensemble_ca(predictions, config),
        EnsembleMethod::EMcv => ensemble_cv(predictions, config),
        EnsembleMethod::EMci => ensemble_ci(predictions, config),
        EnsembleMethod::EMmode => ensemble_mode(predictions, config),
        EnsembleMethod::EMfreq => ensemble_freq(predictions, config),
    }
}

fn ensemble_mean(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    let probability: Vec<f64> = predictions
        .iter()
        .map(|row| row.iter().sum::<f64>() / row.len() as f64)
        .collect();

    let binary = probability.iter().map(|&p| p >= config.threshold).collect();

    EnsembleResult {
        probability,
        binary,
        uncertainty: None,
        model_binaries: None,
    }
}

fn ensemble_median(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    let probability: Vec<f64> = predictions
        .iter()
        .map(|row| {
            let mut sorted = row.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let n = sorted.len();
            if n % 2 == 0 {
                (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
            } else {
                sorted[n / 2]
            }
        })
        .collect();

    let binary = probability.iter().map(|&p| p >= config.threshold).collect();

    EnsembleResult {
        probability,
        binary,
        uncertainty: None,
        model_binaries: None,
    }
}

fn ensemble_wmean(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    let n_models = if !predictions.is_empty() {
        predictions[0].len()
    } else {
        0
    };
    let weights = config
        .weights
        .clone()
        .unwrap_or_else(|| vec![1.0 / n_models as f64; n_models]);
    let w_sum: f64 = weights.iter().sum();

    let probability: Vec<f64> = predictions
        .iter()
        .map(|row| {
            row.iter()
                .zip(weights.iter())
                .map(|(p, w)| p * w)
                .sum::<f64>()
                / w_sum
        })
        .collect();

    let binary = probability.iter().map(|&p| p >= config.threshold).collect();

    EnsembleResult {
        probability,
        binary,
        uncertainty: None,
        model_binaries: None,
    }
}

fn ensemble_ca(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    let n_models = if !predictions.is_empty() {
        predictions[0].len()
    } else {
        0
    };

    let model_binaries: Vec<Vec<bool>> = predictions
        .iter()
        .map(|row| row.iter().map(|&p| p >= config.threshold).collect())
        .collect();

    // Committee averaging: proportion of models voting positive
    let probability: Vec<f64> = model_binaries
        .iter()
        .map(|row| row.iter().filter(|&&b| b).count() as f64 / n_models as f64)
        .collect();

    let binary = probability.iter().map(|&p| p >= 0.5).collect();

    EnsembleResult {
        probability,
        binary,
        uncertainty: None,
        model_binaries: Some(model_binaries),
    }
}

fn ensemble_cv(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    // CV = std / mean (coefficient of variation = uncertainty)
    let mut probability = Vec::new();
    let mut uncertainty = Vec::new();

    for row in predictions {
        let mean = row.iter().sum::<f64>() / row.len() as f64;
        let var = row.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / row.len() as f64;
        let std = var.sqrt();

        probability.push(mean);
        uncertainty.push(if mean > 0.0 { std / mean } else { 0.0 });
    }

    let binary = probability.iter().map(|&p| p >= config.threshold).collect();

    EnsembleResult {
        probability,
        binary,
        uncertainty: Some(uncertainty),
        model_binaries: None,
    }
}

fn ensemble_ci(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    // 95% CI width = 1.96 * std / sqrt(n)
    let mut probability = Vec::new();
    let mut uncertainty = Vec::new();

    for row in predictions {
        let n = row.len() as f64;
        let mean = row.iter().sum::<f64>() / n;
        let var = row.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
        let std = var.sqrt();

        probability.push(mean);
        uncertainty.push(1.96 * std / n.sqrt());
    }

    let binary = probability.iter().map(|&p| p >= config.threshold).collect();

    EnsembleResult {
        probability,
        binary,
        uncertainty: Some(uncertainty),
        model_binaries: None,
    }
}

fn ensemble_mode(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    let n_models = if !predictions.is_empty() {
        predictions[0].len()
    } else {
        0
    };

    let model_binaries: Vec<Vec<bool>> = predictions
        .iter()
        .map(|row| row.iter().map(|&p| p >= config.threshold).collect())
        .collect();

    // Mode: most common binary prediction
    let binary: Vec<bool> = model_binaries
        .iter()
        .map(|row| {
            let n_pos = row.iter().filter(|&&b| b).count();
            n_pos > n_models / 2
        })
        .collect();

    // Probability = proportion voting positive (same as EMfreq for mode)
    let probability: Vec<f64> = model_binaries
        .iter()
        .map(|row| row.iter().filter(|&&b| b).count() as f64 / n_models as f64)
        .collect();

    EnsembleResult {
        probability,
        binary,
        uncertainty: None,
        model_binaries: Some(model_binaries),
    }
}

fn ensemble_freq(predictions: &[Vec<f64>], config: &EnsembleConfig) -> EnsembleResult {
    let n_models = if !predictions.is_empty() {
        predictions[0].len()
    } else {
        0
    };

    let model_binaries: Vec<Vec<bool>> = predictions
        .iter()
        .map(|row| row.iter().map(|&p| p >= config.threshold).collect())
        .collect();

    // Frequency: proportion of models predicting presence
    let probability: Vec<f64> = model_binaries
        .iter()
        .map(|row| row.iter().filter(|&&b| b).count() as f64 / n_models as f64)
        .collect();

    let binary = probability.iter().map(|&p| p >= config.threshold).collect();

    EnsembleResult {
        probability,
        binary,
        uncertainty: None,
        model_binaries: Some(model_binaries),
    }
}

/// Apply binary metric filter: keep pixels where metric meets threshold.
pub fn apply_metric_filter(
    probability: &[f64],
    metric_value: f64,
    metric_threshold: f64,
    filter_type: FilterType,
) -> Vec<Option<f64>> {
    probability
        .iter()
        .map(|&p| {
            let passes = match filter_type {
                FilterType::GreaterEqual => metric_value >= metric_threshold,
                FilterType::LessEqual => metric_value <= metric_threshold,
                FilterType::Between(min, max) => metric_value >= min && metric_value <= max,
            };
            if passes {
                Some(p)
            } else {
                None
            }
        })
        .collect()
}

#[derive(Debug, Clone)]
pub enum FilterType {
    GreaterEqual,
    LessEqual,
    Between(f64, f64),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_predictions() -> Vec<Vec<f64>> {
        // 4 samples, 3 models
        vec![
            vec![0.8, 0.7, 0.9], // sample 0
            vec![0.3, 0.4, 0.2], // sample 1
            vec![0.6, 0.5, 0.7], // sample 2
            vec![0.1, 0.2, 0.1], // sample 3
        ]
    }

    #[test]
    fn test_ensemble_mean() {
        let pred = mock_predictions();
        let config = EnsembleConfig {
            method: EnsembleMethod::EMmean,
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);

        assert_eq!(result.probability.len(), 4);
        assert!((result.probability[0] - 0.8).abs() < 0.01); // mean of 0.8, 0.7, 0.9
        assert!((result.probability[1] - 0.3).abs() < 0.01); // mean of 0.3, 0.4, 0.2
        assert!(result.binary[0]); // 0.8 >= 0.5
        assert!(!result.binary[1]); // 0.3 < 0.5
    }

    #[test]
    fn test_ensemble_median() {
        let pred = mock_predictions();
        let config = EnsembleConfig {
            method: EnsembleMethod::EMmedian,
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);

        assert_eq!(result.probability.len(), 4);
        assert!((result.probability[0] - 0.8).abs() < 0.01); // median of 0.7, 0.8, 0.9
    }

    #[test]
    fn test_ensemble_wmean() {
        let pred = mock_predictions();
        let config = EnsembleConfig {
            method: EnsembleMethod::EMwmean,
            weights: Some(vec![2.0, 1.0, 1.0]),
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);

        // For sample 0: (0.8*2 + 0.7*1 + 0.9*1) / 4 = 3.2/4 = 0.8
        assert!((result.probability[0] - 0.8).abs() < 0.01);
    }

    #[test]
    fn test_ensemble_ca() {
        let pred = mock_predictions();
        let config = EnsembleConfig {
            method: EnsembleMethod::EMca,
            threshold: 0.5,
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);

        // Sample 0: 3/3 models vote positive → 1.0
        assert!((result.probability[0] - 1.0).abs() < 0.01);
        assert!(result.binary[0]);

        // Sample 1: 0/3 models vote positive → 0.0
        assert!((result.probability[1] - 0.0).abs() < 0.01);
        assert!(!result.binary[1]);

        assert!(result.model_binaries.is_some());
    }

    #[test]
    fn test_ensemble_cv() {
        let pred = mock_predictions();
        let config = EnsembleConfig {
            method: EnsembleMethod::EMcv,
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);

        assert!(result.uncertainty.is_some());
        let unc = result.uncertainty.as_ref().unwrap();
        // Sample 0: low CV (values close together)
        assert!(unc[0] < 0.2);
        // Sample 1: higher CV
        assert!(unc[1] < 0.5);
    }

    #[test]
    fn test_ensemble_ci() {
        let pred = mock_predictions();
        let config = EnsembleConfig {
            method: EnsembleMethod::EMci,
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);

        assert!(result.uncertainty.is_some());
        let unc = result.uncertainty.as_ref().unwrap();
        // CI width should be small for consistent models
        assert!(unc[0] < 0.5);
    }

    #[test]
    fn test_ensemble_mode() {
        let pred = mock_predictions();
        let config = EnsembleConfig {
            method: EnsembleMethod::EMmode,
            threshold: 0.5,
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);

        // Sample 0: 3/3 positive → mode = true
        assert!(result.binary[0]);
        // Sample 1: 0/3 positive → mode = false
        assert!(!result.binary[1]);
    }

    #[test]
    fn test_ensemble_freq() {
        let pred = mock_predictions();
        let config = EnsembleConfig {
            method: EnsembleMethod::EMfreq,
            threshold: 0.5,
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);

        // Sample 0: 3/3 positive → freq = 1.0
        assert!((result.probability[0] - 1.0).abs() < 0.01);
        // Sample 2: 3/3 positive (0.6, 0.5, 0.7 all >= 0.5) → freq = 1.0
        assert!((result.probability[2] - 1.0).abs() < 0.01);
    }

    #[test]
    fn test_metric_filter() {
        let prob = vec![0.8, 0.3, 0.6, 0.1];
        let filtered = apply_metric_filter(&prob, 0.85, 0.7, FilterType::GreaterEqual);
        assert_eq!(filtered[0], Some(0.8)); // 0.85 >= 0.7
        assert_eq!(filtered[1], Some(0.3)); // 0.85 >= 0.7
    }

    #[test]
    fn test_metric_filter_reject() {
        let prob = vec![0.8, 0.3, 0.6, 0.1];
        let filtered = apply_metric_filter(&prob, 0.5, 0.7, FilterType::GreaterEqual);
        assert_eq!(filtered[0], None); // 0.5 < 0.7
        assert_eq!(filtered[1], None);
    }

    #[test]
    fn test_empty_predictions() {
        let pred: Vec<Vec<f64>> = vec![];
        let config = EnsembleConfig::default();
        let result = ensemble_predict(&pred, &config);
        assert!(result.probability.is_empty());
    }

    #[test]
    fn test_single_model() {
        let pred = vec![vec![0.7], vec![0.3]];
        let config = EnsembleConfig {
            method: EnsembleMethod::EMmean,
            ..Default::default()
        };
        let result = ensemble_predict(&pred, &config);
        assert!((result.probability[0] - 0.7).abs() < 0.01);
        assert!((result.probability[1] - 0.3).abs() < 0.01);
    }
}
