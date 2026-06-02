//! CTA: Classification Tree Algorithm for SDM.
//!
//! Implements a decision tree using Gini impurity for splitting.
//! Pure Rust, no external dependencies.

#![allow(dead_code, clippy::needless_range_loop)]

use crate::model_trait::*;
use serde::{Deserialize, Serialize};

/// CTA configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CtaConfig {
    /// Maximum tree depth.
    pub max_depth: usize,
    /// Minimum samples to split a node.
    pub min_samples_split: usize,
    /// Minimum samples in a leaf.
    pub min_samples_leaf: usize,
}

impl Default for CtaConfig {
    fn default() -> Self {
        Self {
            max_depth: 10,
            min_samples_split: 5,
            min_samples_leaf: 2,
        }
    }
}

/// A node in the decision tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TreeNode {
    /// Leaf node: predicted probability.
    Leaf { probability: f64 },
    /// Internal node: split on feature `feature_index` at `threshold`.
    Internal {
        feature_index: usize,
        threshold: f64,
        left: Box<TreeNode>,
        right: Box<TreeNode>,
    },
}

/// Trained CTA model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CtaModel {
    root: Option<TreeNode>,
    variable_names: Vec<String>,
    feature_importances: Vec<f64>,
}

impl CtaModel {
    pub fn new(_config: &CtaConfig) -> Self {
        Self {
            root: None,
            variable_names: Vec::new(),
            feature_importances: Vec::new(),
        }
    }

    fn predict_node(node: &TreeNode, features: &[f64]) -> f64 {
        match node {
            TreeNode::Leaf { probability } => *probability,
            TreeNode::Internal {
                feature_index,
                threshold,
                left,
                right,
            } => {
                if features[*feature_index] <= *threshold {
                    Self::predict_node(left, features)
                } else {
                    Self::predict_node(right, features)
                }
            }
        }
    }
}

impl SdmModel for CtaModel {
    fn name(&self) -> &str {
        "CTA"
    }

    fn description(&self) -> &str {
        "Classification Tree Algorithm (decision tree with Gini impurity)"
    }

    fn train(&mut self, data: &TrainingData) -> Result<(), String> {
        let n = data.n_samples();
        let p = data.n_features();

        if n == 0 || p == 0 {
            return Err("Empty training data".to_string());
        }

        self.variable_names = data.variable_names.clone();
        self.feature_importances = vec![0.0; p];

        let config = CtaConfig::default();
        let indices: Vec<usize> = (0..n).collect();

        self.root = Some(build_tree(
            &data.features,
            &data.labels,
            &indices,
            0,
            &config,
            &mut self.feature_importances,
        ));

        // Normalize feature importances
        let total: f64 = self.feature_importances.iter().sum();
        if total > 0.0 {
            for v in &mut self.feature_importances {
                *v /= total;
            }
        }

        Ok(())
    }

    fn predict(&self, features: &[Vec<f64>]) -> Result<Prediction, String> {
        let root = self.root.as_ref().ok_or("Model not trained")?;

        let probability: Vec<f64> = features
            .iter()
            .map(|f| Self::predict_node(root, f))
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
        let loaded: CtaModel =
            serde_json::from_slice(data).map_err(|e| format!("Deserialize error: {e}"))?;
        *self = loaded;
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn SdmModel> {
        Box::new(self.clone())
    }
}

/// Build a decision tree recursively.
pub fn build_tree(
    features: &[Vec<f64>],
    labels: &[f64],
    indices: &[usize],
    depth: usize,
    config: &CtaConfig,
    importances: &mut [f64],
) -> TreeNode {
    let n = indices.len();

    // Compute class probabilities
    let n_pos: f64 = indices.iter().filter(|&&i| labels[i] >= 0.5).count() as f64;
    let prob = n_pos / n.max(1) as f64;

    // Stopping criteria
    if depth >= config.max_depth
        || n < config.min_samples_split
        || n_pos == 0.0
        || n_pos == n as f64
    {
        return TreeNode::Leaf { probability: prob };
    }

    // Find best split
    let mut best_gini = f64::INFINITY;
    let mut best_feature = 0;
    let mut best_threshold = 0.0;
    let p = features[0].len();

    for j in 0..p {
        // Get unique values for feature j
        let mut values: Vec<f64> = indices.iter().map(|&i| features[i][j]).collect();
        values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        values.dedup();

        // Try midpoints between consecutive values
        for w in values.windows(2) {
            let threshold = (w[0] + w[1]) / 2.0;

            let mut left_pos = 0.0f64;
            let mut left_count = 0.0f64;
            let mut right_pos = 0.0f64;
            let mut right_count = 0.0f64;

            for &i in indices {
                if features[i][j] <= threshold {
                    left_count += 1.0;
                    if labels[i] >= 0.5 {
                        left_pos += 1.0;
                    }
                } else {
                    right_count += 1.0;
                    if labels[i] >= 0.5 {
                        right_pos += 1.0;
                    }
                }
            }

            if left_count < config.min_samples_leaf as f64
                || right_count < config.min_samples_leaf as f64
            {
                continue;
            }

            // Gini impurity
            let left_gini = if left_count > 0.0 {
                let p_l = left_pos / left_count;
                1.0 - p_l * p_l - (1.0 - p_l) * (1.0 - p_l)
            } else {
                0.0
            };

            let right_gini = if right_count > 0.0 {
                let p_r = right_pos / right_count;
                1.0 - p_r * p_r - (1.0 - p_r) * (1.0 - p_r)
            } else {
                0.0
            };

            let weighted_gini =
                (left_count * left_gini + right_count * right_gini) / n as f64;

            if weighted_gini < best_gini {
                best_gini = weighted_gini;
                best_feature = j;
                best_threshold = threshold;
            }
        }
    }

    if best_gini == f64::INFINITY {
        return TreeNode::Leaf { probability: prob };
    }

    // Record feature importance (Gini decrease)
    let parent_gini = 1.0 - prob * prob - (1.0 - prob) * (1.0 - prob);
    importances[best_feature] += (parent_gini - best_gini) * n as f64;

    // Split indices
    let (left_idx, right_idx): (Vec<usize>, Vec<usize>) = indices
        .iter()
        .partition(|&&i| features[i][best_feature] <= best_threshold);

    let left = build_tree(features, labels, &left_idx, depth + 1, config, importances);
    let right = build_tree(features, labels, &right_idx, depth + 1, config, importances);

    TreeNode::Internal {
        feature_index: best_feature,
        threshold: best_threshold,
        left: Box::new(left),
        right: Box::new(right),
    }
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
    fn test_cta_train_predict() {
        let data = make_data();
        let mut model = CtaModel::new(&CtaConfig::default());
        model.train(&data).unwrap();

        let pred = model.predict(&data.features).unwrap();
        assert_eq!(pred.probability.len(), 8);

        // Should separate well
        for i in 0..4 {
            assert!(pred.probability[i] > 0.5, "Sample {} should be > 0.5", i);
        }
        for i in 4..8 {
            assert!(pred.probability[i] < 0.5, "Sample {} should be < 0.5", i);
        }
    }

    #[test]
    fn test_cta_variable_importance() {
        let data = make_data();
        let mut model = CtaModel::new(&CtaConfig::default());
        model.train(&data).unwrap();

        let importance = model.variable_importance().unwrap();
        assert_eq!(importance.len(), 2);
        // Importance should sum to 1
        let total: f64 = importance.iter().map(|(_, v)| v).sum();
        assert!((total - 1.0).abs() < 0.01);
    }

    #[test]
    fn test_cta_save_load() {
        let data = make_data();
        let mut model = CtaModel::new(&CtaConfig::default());
        model.train(&data).unwrap();

        let bytes = model.save().unwrap();
        let mut loaded = CtaModel::new(&CtaConfig::default());
        loaded.load(&bytes).unwrap();

        let pred1 = model.predict(&data.features).unwrap();
        let pred2 = loaded.predict(&data.features).unwrap();
        for (a, b) in pred1.probability.iter().zip(pred2.probability.iter()) {
            assert!((a - b).abs() < 1e-10);
        }
    }

    #[test]
    fn test_cta_name() {
        let model = CtaModel::new(&CtaConfig::default());
        assert_eq!(model.name(), "CTA");
    }
}
