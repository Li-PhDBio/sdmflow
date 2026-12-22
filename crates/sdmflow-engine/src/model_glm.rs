//! GLM: Generalized Linear Model (logistic regression) for SDM.
//!
//! Implements logistic regression via iteratively reweighted least squares (IRLS).
//! No external dependencies — pure Rust implementation.

#![allow(dead_code, clippy::needless_range_loop, clippy::manual_memcpy)]

use crate::model_trait::*;
use serde::{Deserialize, Serialize};

/// GLM configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlmConfig {
    /// Regularization strength (L2 ridge penalty). 0 = no regularization.
    pub alpha: f64,
    /// Maximum iterations for IRLS.
    pub max_iter: usize,
    /// Convergence tolerance.
    pub tol: f64,
}

impl Default for GlmConfig {
    fn default() -> Self {
        Self {
            alpha: 0.001,
            max_iter: 100,
            tol: 1e-6,
        }
    }
}

/// Trained GLM model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlmModel {
    #[serde(default)]
    config: GlmConfig,
    /// Coefficients (intercept + one per feature).
    pub coefficients: Vec<f64>,
    /// Feature names.
    pub variable_names: Vec<String>,
    /// Intercept (first element of coefficients, kept separate for clarity).
    pub intercept: f64,
}

impl GlmModel {
    pub fn new(config: &GlmConfig) -> Self {
        Self {
            config: config.clone(),
            coefficients: Vec::new(),
            variable_names: Vec::new(),
            intercept: 0.0,
        }
    }

    /// Sigmoid function.
    fn sigmoid(z: f64) -> f64 {
        1.0 / (1.0 + (-z).exp())
    }

    /// Predict probability for a single sample.
    fn predict_single(&self, features: &[f64]) -> f64 {
        let mut z = self.intercept;
        for (i, &x) in features.iter().enumerate() {
            if i < self.coefficients.len() {
                z += self.coefficients[i] * x;
            }
        }
        Self::sigmoid(z)
    }
}

impl SdmModel for GlmModel {
    fn name(&self) -> &str {
        "GLM"
    }

    fn description(&self) -> &str {
        "Generalized Linear Model (logistic regression) with L2 regularization"
    }

    fn train(&mut self, data: &TrainingData) -> Result<(), String> {
        let n = data.n_samples();
        let p = data.n_features();

        if n == 0 || p == 0 {
            return Err("Empty training data".to_string());
        }

        if data.features.len() != n
            || data
                .features
                .iter()
                .any(|r| r.len() != p || r.iter().any(|v| !v.is_finite()))
            || data.labels.iter().any(|&y| y != 0.0 && y != 1.0)
            || data
                .weights
                .as_ref()
                .is_some_and(|w| w.len() != n || w.iter().any(|&v| !v.is_finite() || v < 0.0))
            || !self.config.alpha.is_finite()
            || self.config.alpha < 0.0
            || !self.config.tol.is_finite()
            || self.config.tol <= 0.0
        {
            return Err("SDMFLOW_INVALID_TRAINING_DATA".into());
        }
        for class in [0.0, 1.0] {
            if !(0..n).any(|i| {
                data.labels[i] == class && data.weights.as_ref().map_or(true, |w| w[i] > 0.0)
            }) {
                return Err("SDMFLOW_SINGLE_CLASS".into());
            }
        }

        // Initialize coefficients to zero
        let mut beta = vec![0.0f64; p + 1]; // +1 for intercept

        let config = &self.config;
        let mut converged = false;

        // IRLS (Iteratively Reweighted Least Squares)
        for _iter in 0..config.max_iter {
            // Compute predicted probabilities
            let mut eta = vec![0.0f64; n];
            let mut mu = vec![0.0f64; n];

            for i in 0..n {
                eta[i] = beta[0]; // intercept
                for j in 0..p {
                    eta[i] += beta[j + 1] * data.features[i][j];
                }
                mu[i] = Self::sigmoid(eta[i]);
            }

            // Compute working weights and working response
            let mut w = vec![0.0f64; n];
            let mut z = vec![0.0f64; n];

            for i in 0..n {
                let mu_i = mu[i].clamp(1e-10, 1.0 - 1e-10);
                w[i] = mu_i * (1.0 - mu_i);
                z[i] = eta[i] + (data.labels[i] - mu_i) / w[i];
                if let Some(weights) = &data.weights {
                    w[i] *= weights[i];
                }
            }

            // Solve weighted least squares: (X'WX + alpha*I) * beta = X'Wz
            // Build X'WX and X'Wz
            let dim = p + 1;
            let mut xtwx = vec![vec![0.0f64; dim]; dim];
            let mut xtwz = vec![0.0f64; dim];

            for i in 0..n {
                // Row i of X: [1, x_i1, x_i2, ...]
                let mut xi = vec![0.0f64; dim];
                xi[0] = 1.0;
                for j in 0..p {
                    xi[j + 1] = data.features[i][j];
                }

                for j in 0..dim {
                    for k in 0..dim {
                        xtwx[j][k] += w[i] * xi[j] * xi[k];
                    }
                    xtwz[j] += w[i] * xi[j] * z[i];
                }
            }

            // Add L2 regularization (skip intercept)
            for j in 1..dim {
                xtwx[j][j] += config.alpha;
            }

            // Solve via Gaussian elimination
            let new_beta = solve_linear_system(&xtwx, &xtwz)?;

            // Check convergence
            let delta: f64 = beta
                .iter()
                .zip(new_beta.iter())
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();

            beta = new_beta;

            if delta < config.tol {
                converged = true;
                break;
            }
        }

        if !converged {
            return Err("SDMFLOW_GLM_NOT_CONVERGED".into());
        }
        self.variable_names = data.variable_names.clone();
        self.intercept = beta[0];
        self.coefficients = beta[1..].to_vec();

        Ok(())
    }

    fn predict(&self, features: &[Vec<f64>]) -> Result<Prediction, String> {
        if self.coefficients.is_empty()
            || features.iter().any(|row| {
                row.len() != self.coefficients.len() || row.iter().any(|x| !x.is_finite())
            })
        {
            return Err("SDMFLOW_INVALID_PREDICTORS".into());
        }
        let probability: Vec<f64> = features.iter().map(|f| self.predict_single(f)).collect();

        Ok(Prediction {
            probability,
            binary: None,
        })
    }

    fn variable_importance(&self) -> Option<Vec<(String, f64)>> {
        if self.coefficients.is_empty() || self.variable_names.is_empty() {
            return None;
        }
        Some(
            self.variable_names
                .iter()
                .zip(self.coefficients.iter())
                .map(|(name, coeff)| (name.clone(), coeff.abs()))
                .collect(),
        )
    }

    fn save(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(self).map_err(|e| format!("Serialize error: {e}"))
    }

    fn load(&mut self, data: &[u8]) -> Result<(), String> {
        let loaded: GlmModel =
            serde_json::from_slice(data).map_err(|e| format!("Deserialize error: {e}"))?;
        *self = loaded;
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn SdmModel> {
        Box::new(self.clone())
    }
}

/// Solve linear system Ax = b via Gaussian elimination with partial pivoting.
fn solve_linear_system(a: &[Vec<f64>], b: &[f64]) -> Result<Vec<f64>, String> {
    let n = b.len();
    if a.len() != n {
        return Err("Matrix dimension mismatch".to_string());
    }

    // Augmented matrix
    let mut aug: Vec<Vec<f64>> = a
        .iter()
        .zip(b.iter())
        .map(|(row, &bi)| {
            let mut r = row.clone();
            r.push(bi);
            r
        })
        .collect();

    // Forward elimination with partial pivoting
    for col in 0..n {
        // Find pivot
        let mut max_val = aug[col][col].abs();
        let mut max_row = col;
        for row in (col + 1)..n {
            if aug[row][col].abs() > max_val {
                max_val = aug[row][col].abs();
                max_row = row;
            }
        }

        if max_val < 1e-15 {
            return Err("Singular matrix".to_string());
        }

        // Swap rows
        aug.swap(col, max_row);

        // Eliminate
        let pivot = aug[col][col];
        for row in (col + 1)..n {
            let factor = aug[row][col] / pivot;
            for j in col..=n {
                aug[row][j] -= factor * aug[col][j];
            }
        }
    }

    // Back substitution
    let mut x = vec![0.0f64; n];
    for i in (0..n).rev() {
        let mut sum = aug[i][n];
        for j in (i + 1)..n {
            sum -= aug[i][j] * x[j];
        }
        x[i] = sum / aug[i][i];
    }

    Ok(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glm_train_predict() {
        // Simple linearly separable data
        let data = TrainingData {
            features: vec![
                vec![2.0, 3.0],
                vec![3.0, 4.0],
                vec![4.0, 5.0],
                vec![5.0, 6.0],
                vec![-2.0, -3.0],
                vec![-3.0, -4.0],
                vec![-4.0, -5.0],
                vec![-5.0, -6.0],
            ],
            labels: vec![1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
            weights: None,
            variable_names: vec!["x1".to_string(), "x2".to_string()],
            fold_ids: None,
        };

        let mut model = GlmModel::new(&GlmConfig::default());
        model.train(&data).unwrap();

        // Predict on training data
        let pred = model.predict(&data.features).unwrap();
        assert_eq!(pred.probability.len(), 8);

        // First 4 should be high probability
        for i in 0..4 {
            assert!(
                pred.probability[i] > 0.5,
                "Sample {} should be > 0.5, got {}",
                i,
                pred.probability[i]
            );
        }
        // Last 4 should be low probability
        for i in 4..8 {
            assert!(
                pred.probability[i] < 0.5,
                "Sample {} should be < 0.5, got {}",
                i,
                pred.probability[i]
            );
        }
    }

    #[test]
    fn test_glm_variable_importance() {
        let data = TrainingData {
            features: vec![
                vec![1.0, 2.0],
                vec![3.0, 4.0],
                vec![5.0, 6.0],
                vec![7.0, 8.0],
            ],
            labels: vec![1.0, 1.0, 0.0, 0.0],
            weights: None,
            variable_names: vec!["bio1".to_string(), "bio2".to_string()],
            fold_ids: None,
        };

        let mut model = GlmModel::new(&GlmConfig::default());
        model.train(&data).unwrap();

        let importance = model.variable_importance().unwrap();
        assert_eq!(importance.len(), 2);
        assert_eq!(importance[0].0, "bio1");
        assert_eq!(importance[1].0, "bio2");
    }

    #[test]
    fn test_glm_save_load() {
        let data = TrainingData {
            features: vec![
                vec![1.0, 2.0],
                vec![3.0, 4.0],
                vec![5.0, 6.0],
                vec![7.0, 8.0],
            ],
            labels: vec![1.0, 1.0, 0.0, 0.0],
            weights: None,
            variable_names: vec!["x1".to_string(), "x2".to_string()],
            fold_ids: None,
        };

        let mut model = GlmModel::new(&GlmConfig::default());
        model.train(&data).unwrap();

        let bytes = model.save().unwrap();
        let mut loaded = GlmModel::new(&GlmConfig::default());
        loaded.load(&bytes).unwrap();

        // Predictions should match
        let pred1 = model.predict(&data.features).unwrap();
        let pred2 = loaded.predict(&data.features).unwrap();

        for (a, b) in pred1.probability.iter().zip(pred2.probability.iter()) {
            assert!((a - b).abs() < 1e-10);
        }
    }

    #[test]
    fn test_solve_linear_system() {
        // 2x + y = 5
        // x + 3y = 10
        let a = vec![vec![2.0, 1.0], vec![1.0, 3.0]];
        let b = vec![5.0, 10.0];
        let x = solve_linear_system(&a, &b).unwrap();
        assert!((x[0] - 1.0).abs() < 1e-10);
        assert!((x[1] - 3.0).abs() < 1e-10);
    }

    #[test]
    fn test_glm_name() {
        let model = GlmModel::new(&GlmConfig::default());
        assert_eq!(model.name(), "GLM");
        assert!(!model.requires_java());
        assert!(!model.supports_gpu());
    }
}

#[test]
fn weighted_intercept_and_invalid_weights() {
    let mut d = TrainingData {
        features: vec![vec![0.]; 2],
        labels: vec![1., 0.],
        weights: Some(vec![3., 1.]),
        variable_names: vec!["x".into()],
        fold_ids: None,
    };
    let mut m = GlmModel::new(&GlmConfig::default());
    m.train(&d).unwrap();
    assert!((m.predict_single(&[0.]) - 0.75).abs() < 1e-8);
    assert!(m.predict(&[vec![]]).is_err());
    d.weights = Some(vec![1., -1.]);
    assert!(m.train(&d).is_err());
}
