//! XGBoost: Gradient Boosting Decision Trees for SDM.
//!
//! Simplified implementation: sequential ensemble of shallow trees
//! with gradient boosting on logistic loss.
//! Pure Rust, no external dependencies.

#![allow(dead_code, clippy::too_many_arguments)]

use crate::model_trait::*;
use serde::{Deserialize, Serialize};

/// XGBoost configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XgbConfig {
    pub n_trees: usize,
    pub max_depth: usize,
    pub learning_rate: f64,
    pub min_samples_leaf: usize,
    pub subsample: f64,  // row subsampling
    pub colsample: f64,  // column subsampling
    pub reg_lambda: f64, // L2 regularization
    pub seed: u64,
}

impl Default for XgbConfig {
    fn default() -> Self {
        Self {
            n_trees: 100,
            max_depth: 4,
            learning_rate: 0.1,
            min_samples_leaf: 5,
            subsample: 0.8,
            colsample: 0.8,
            reg_lambda: 1.0,
            seed: 42,
        }
    }
}

/// A single tree node (same structure as CTA but with leaf scores).
#[derive(Debug, Clone, Serialize, Deserialize)]
enum XgbNode {
    Leaf {
        score: f64,
    },
    Internal {
        feature_index: usize,
        threshold: f64,
        left: Box<XgbNode>,
        right: Box<XgbNode>,
    },
}

/// Trained XGBoost model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XgbModel {
    trees: Vec<XgbNode>,
    base_score: f64,
    variable_names: Vec<String>,
    feature_importances: Vec<f64>,
    config_snapshot: XgbConfig,
}

impl XgbModel {
    pub fn new(config: &XgbConfig) -> Self {
        Self {
            trees: Vec::new(),
            base_score: 0.0,
            variable_names: Vec::new(),
            feature_importances: Vec::new(),
            config_snapshot: config.clone(),
        }
    }

    fn predict_raw(&self, features: &[f64]) -> f64 {
        let mut score = self.base_score;
        for tree in &self.trees {
            score += self.config_snapshot.learning_rate * predict_node(tree, features);
        }
        score
    }

    fn sigmoid(x: f64) -> f64 {
        1.0 / (1.0 + (-x).exp())
    }
}

impl SdmModel for XgbModel {
    fn name(&self) -> &str {
        "XGBoost"
    }
    fn description(&self) -> &str {
        "Gradient Boosting Decision Trees"
    }

    fn train(&mut self, data: &TrainingData) -> Result<(), String> {
        let n = data.n_samples();
        let p = data.n_features();
        if n == 0 || p == 0 {
            return Err("Empty training data".to_string());
        }

        self.variable_names = data.variable_names.clone();
        self.feature_importances = vec![0.0; p];

        let config = &self.config_snapshot;
        let mut rng = config.seed.max(1);

        // Initialize with log-odds of mean
        let mean_label: f64 = data.labels.iter().sum::<f64>() / n as f64;
        let mean_label = mean_label.clamp(0.01, 0.99);
        self.base_score = (mean_label / (1.0 - mean_label)).ln();

        // Working predictions (in log-odds space)
        let mut f = vec![self.base_score; n];

        for _tree_idx in 0..config.n_trees {
            // Compute probabilities and gradients
            let mut prob = vec![0.0f64; n];
            let mut gradient = vec![0.0f64; n]; // negative gradient for logistic loss

            for i in 0..n {
                prob[i] = Self::sigmoid(f[i]);
                gradient[i] = data.labels[i] - prob[i]; // d/d(f) of log-loss
            }

            // Subsample rows
            let row_mask: Vec<bool> = (0..n)
                .map(|_| xorshift_double(&mut rng) < config.subsample)
                .collect();
            let active_rows: Vec<usize> = (0..n).filter(|&i| row_mask[i]).collect();

            if active_rows.is_empty() {
                continue;
            }

            // Subsample columns
            let col_mask: Vec<bool> = (0..p)
                .map(|_| xorshift_double(&mut rng) < config.colsample)
                .collect();
            let active_cols: Vec<usize> = (0..p).filter(|&j| col_mask[j]).collect();

            if active_cols.is_empty() {
                continue;
            }

            // Build tree on gradient
            let tree = build_xgb_tree(
                &data.features,
                &gradient,
                &active_rows,
                &active_cols,
                0,
                config.max_depth,
                config.min_samples_leaf,
                config.reg_lambda,
            );

            // Update predictions
            for &i in &active_rows {
                f[i] += config.learning_rate * predict_node(&tree, &data.features[i]);
            }

            // Update feature importances
            count_splits(&tree, &mut self.feature_importances);

            self.trees.push(tree);
        }

        // Normalize importances
        let total: f64 = self.feature_importances.iter().sum();
        if total > 0.0 {
            for v in &mut self.feature_importances {
                *v /= total;
            }
        }

        Ok(())
    }

    fn predict(&self, features: &[Vec<f64>]) -> Result<Prediction, String> {
        let probability: Vec<f64> = features
            .iter()
            .map(|f| Self::sigmoid(self.predict_raw(f)))
            .collect();
        Ok(Prediction {
            probability,
            binary: None,
        })
    }

    fn variable_importance(&self) -> Option<Vec<(String, f64)>> {
        if self.feature_importances.is_empty() || self.variable_names.is_empty() {
            return None;
        }
        Some(
            self.variable_names
                .iter()
                .zip(self.feature_importances.iter())
                .map(|(name, imp)| (name.clone(), *imp))
                .collect(),
        )
    }

    fn save(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(self).map_err(|e| format!("Serialize error: {e}"))
    }

    fn load(&mut self, data: &[u8]) -> Result<(), String> {
        *self = serde_json::from_slice(data).map_err(|e| format!("Deserialize error: {e}"))?;
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn SdmModel> {
        Box::new(self.clone())
    }
}

fn predict_node(node: &XgbNode, features: &[f64]) -> f64 {
    match node {
        XgbNode::Leaf { score } => *score,
        XgbNode::Internal {
            feature_index,
            threshold,
            left,
            right,
        } => {
            if features[*feature_index] <= *threshold {
                predict_node(left, features)
            } else {
                predict_node(right, features)
            }
        }
    }
}

fn count_splits(node: &XgbNode, importances: &mut [f64]) {
    match node {
        XgbNode::Leaf { .. } => {}
        XgbNode::Internal {
            feature_index,
            left,
            right,
            ..
        } => {
            importances[*feature_index] += 1.0;
            count_splits(left, importances);
            count_splits(right, importances);
        }
    }
}

fn build_xgb_tree(
    features: &[Vec<f64>],
    gradient: &[f64],
    row_indices: &[usize],
    col_indices: &[usize],
    depth: usize,
    max_depth: usize,
    min_leaf: usize,
    reg_lambda: f64,
) -> XgbNode {
    if depth >= max_depth || row_indices.len() < min_leaf * 2 {
        let sum_g: f64 = row_indices.iter().map(|&i| gradient[i]).sum();
        let count = row_indices.len() as f64;
        let score = sum_g / (count + reg_lambda);
        return XgbNode::Leaf { score };
    }

    // Find best split
    let mut best_gain = 0.0f64;
    let mut best_feature = 0usize;
    let mut best_threshold = 0.0f64;

    let sum_g: f64 = row_indices.iter().map(|&i| gradient[i]).sum();
    let count = row_indices.len() as f64;
    let parent_score = sum_g / (count + reg_lambda);

    for &j in col_indices {
        let mut values: Vec<(f64, f64)> = row_indices
            .iter()
            .map(|&i| (features[i][j], gradient[i]))
            .collect();
        values.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        let mut left_sum = 0.0f64;
        let mut left_count = 0.0f64;

        for w in values.windows(2) {
            left_sum += w[0].1;
            left_count += 1.0;
            let right_sum = sum_g - left_sum;
            let right_count = count - left_count;

            if left_count < min_leaf as f64 || right_count < min_leaf as f64 {
                continue;
            }

            let left_score = left_sum / (left_count + reg_lambda);
            let right_score = right_sum / (right_count + reg_lambda);

            // Gain = left_count * left_score^2 + right_count * right_score^2 - count * parent_score^2
            let gain = left_count * left_score * left_score
                + right_count * right_score * right_score
                - count * parent_score * parent_score;

            if gain > best_gain {
                best_gain = gain;
                best_feature = j;
                best_threshold = (w[0].0 + w[1].0) / 2.0;
            }
        }
    }

    if best_gain <= 0.0 {
        let score = sum_g / (count + reg_lambda);
        return XgbNode::Leaf { score };
    }

    let (left_idx, right_idx): (Vec<usize>, Vec<usize>) = row_indices
        .iter()
        .partition(|&&i| features[i][best_feature] <= best_threshold);

    let left = build_xgb_tree(
        features,
        gradient,
        &left_idx,
        col_indices,
        depth + 1,
        max_depth,
        min_leaf,
        reg_lambda,
    );
    let right = build_xgb_tree(
        features,
        gradient,
        &right_idx,
        col_indices,
        depth + 1,
        max_depth,
        min_leaf,
        reg_lambda,
    );

    XgbNode::Internal {
        feature_index: best_feature,
        threshold: best_threshold,
        left: Box::new(left),
        right: Box::new(right),
    }
}

fn xorshift_double(state: &mut u64) -> f64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 11) as f64 / ((1u64 << 53) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_data() -> TrainingData {
        TrainingData {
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
        }
    }

    #[test]
    fn test_xgb_train_predict() {
        let data = make_data();
        let mut model = XgbModel::new(&XgbConfig::default());
        model.train(&data).unwrap();

        let pred = model.predict(&data.features).unwrap();
        for i in 0..4 {
            assert!(
                pred.probability[i] > 0.5,
                "Sample {} should be > 0.5, got {}",
                i,
                pred.probability[i]
            );
        }
        for i in 4..8 {
            assert!(
                pred.probability[i] < 0.55,
                "Sample {} should be < 0.55, got {}",
                i,
                pred.probability[i]
            );
        }
    }

    #[test]
    fn test_xgb_name() {
        let model = XgbModel::new(&XgbConfig::default());
        assert_eq!(model.name(), "XGBoost");
    }

    #[test]
    fn test_xgb_save_load() {
        let data = make_data();
        let mut model = XgbModel::new(&XgbConfig::default());
        model.train(&data).unwrap();

        let bytes = model.save().unwrap();
        let mut loaded = XgbModel::new(&XgbConfig::default());
        loaded.load(&bytes).unwrap();

        let p1 = model.predict(&data.features).unwrap();
        let p2 = loaded.predict(&data.features).unwrap();
        for (a, b) in p1.probability.iter().zip(p2.probability.iter()) {
            assert!((a - b).abs() < 1e-10);
        }
    }
}
