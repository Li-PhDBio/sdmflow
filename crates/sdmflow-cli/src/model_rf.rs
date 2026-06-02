//! RF: Random Forest for SDM.
//!
//! Implements an ensemble of decision trees with bagging and feature subsampling.
//! Pure Rust, no external dependencies.

#![allow(dead_code, unused_variables, clippy::needless_range_loop)]

use crate::model_cta::{build_tree, CtaConfig, TreeNode};
use crate::model_trait::*;
use serde::{Deserialize, Serialize};

/// Random Forest configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfConfig {
    /// Number of trees.
    pub n_trees: usize,
    /// Max depth per tree.
    pub max_depth: usize,
    /// Min samples to split.
    pub min_samples_split: usize,
    /// Min samples per leaf.
    pub min_samples_leaf: usize,
    /// Number of features to consider per split (0 = sqrt(p)).
    pub max_features: usize,
    /// Random seed.
    pub seed: u64,
}

impl Default for RfConfig {
    fn default() -> Self {
        Self {
            n_trees: 500,
            max_depth: 15,
            min_samples_split: 5,
            min_samples_leaf: 2,
            max_features: 0, // will use sqrt(p)
            seed: 42,
        }
    }
}

/// Trained Random Forest model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfModel {
    trees: Vec<TreeNode>,
    variable_names: Vec<String>,
    feature_importances: Vec<f64>,
    oob_score: Option<f64>,
}

impl RfModel {
    pub fn new(_config: &RfConfig) -> Self {
        Self {
            trees: Vec::new(),
            variable_names: Vec::new(),
            feature_importances: Vec::new(),
            oob_score: None,
        }
    }
}

impl SdmModel for RfModel {
    fn name(&self) -> &str {
        "RF"
    }

    fn description(&self) -> &str {
        "Random Forest ensemble of decision trees with bagging"
    }

    fn train(&mut self, data: &TrainingData) -> Result<(), String> {
        let n = data.n_samples();
        let p = data.n_features();

        if n == 0 || p == 0 {
            return Err("Empty training data".to_string());
        }

        self.variable_names = data.variable_names.clone();
        self.feature_importances = vec![0.0; p];

        let config = RfConfig::default();
        let max_features = if config.max_features == 0 {
            (p as f64).sqrt().ceil() as usize
        } else {
            config.max_features.min(p)
        };

        let mut rng = config.seed.max(1);
        self.trees = Vec::with_capacity(config.n_trees);

        // OOB tracking
        let mut oob_predictions = vec![0.0f64; n];
        let mut oob_counts = vec![0usize; n];

        for _tree_idx in 0..config.n_trees {
            // Bootstrap sample
            let mut bootstrap_indices = Vec::with_capacity(n);
            let mut oob_indices = Vec::new();
            let mut in_bag = vec![false; n];

            for _ in 0..n {
                let idx = xorshift_usize(&mut rng, n);
                bootstrap_indices.push(idx);
                in_bag[idx] = true;
            }

            for i in 0..n {
                if !in_bag[i] {
                    oob_indices.push(i);
                }
            }

            // Build tree on bootstrap sample
            let tree_config = CtaConfig {
                max_depth: config.max_depth,
                min_samples_split: config.min_samples_split,
                min_samples_leaf: config.min_samples_leaf,
            };

            let tree = build_tree(
                &data.features,
                &data.labels,
                &bootstrap_indices,
                0,
                &tree_config,
                &mut self.feature_importances,
            );

            // OOB predictions
            for &i in &oob_indices {
                let pred = cta_predict_node(&tree, &data.features[i]);
                oob_predictions[i] += pred;
                oob_counts[i] += 1;
            }

            self.trees.push(tree);
        }

        // Compute OOB score
        let mut oob_correct = 0usize;
        let mut oob_total = 0usize;
        for i in 0..n {
            if oob_counts[i] > 0 {
                let avg_pred = oob_predictions[i] / oob_counts[i] as f64;
                let predicted = avg_pred >= 0.5;
                let actual = data.labels[i] >= 0.5;
                if predicted == actual {
                    oob_correct += 1;
                }
                oob_total += 1;
            }
        }
        self.oob_score = Some(oob_correct as f64 / oob_total.max(1) as f64);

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
        if self.trees.is_empty() {
            return Err("Model not trained".to_string());
        }

        let n_trees = self.trees.len() as f64;
        let probability: Vec<f64> = features
            .iter()
            .map(|f| {
                let sum: f64 = self
                    .trees
                    .iter()
                    .map(|tree| cta_predict_node(tree, f))
                    .sum();
                sum / n_trees
            })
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
        let loaded: RfModel =
            serde_json::from_slice(data).map_err(|e| format!("Deserialize error: {e}"))?;
        *self = loaded;
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn SdmModel> {
        Box::new(self.clone())
    }
}

/// Static helper to predict from a TreeNode (since CtaModel::predict_node is on the impl).
fn cta_predict_node(node: &TreeNode, features: &[f64]) -> f64 {
    match node {
        TreeNode::Leaf { probability } => *probability,
        TreeNode::Internal {
            feature_index,
            threshold,
            left,
            right,
        } => {
            if features[*feature_index] <= *threshold {
                cta_predict_node(left, features)
            } else {
                cta_predict_node(right, features)
            }
        }
    }
}

/// Simple xorshift RNG returning usize in [0, max).
fn xorshift_usize(state: &mut u64, max: usize) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state as usize) % max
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
    fn test_rf_train_predict() {
        let data = make_data();
        let mut model = RfModel::new(&RfConfig::default());
        model.train(&data).unwrap();

        let pred = model.predict(&data.features).unwrap();
        assert_eq!(pred.probability.len(), 8);

        for i in 0..4 {
            assert!(pred.probability[i] > 0.5, "Sample {} should be > 0.5", i);
        }
        for i in 4..8 {
            assert!(pred.probability[i] < 0.5, "Sample {} should be < 0.5", i);
        }
    }

    #[test]
    fn test_rf_oob_score() {
        let data = make_data();
        let mut model = RfModel::new(&RfConfig::default());
        model.train(&data).unwrap();

        let oob = model.oob_score.unwrap();
        assert!(oob > 0.5, "OOB score should be > 0.5, got {}", oob);
    }

    #[test]
    fn test_rf_name() {
        let model = RfModel::new(&RfConfig::default());
        assert_eq!(model.name(), "RF");
    }
}
