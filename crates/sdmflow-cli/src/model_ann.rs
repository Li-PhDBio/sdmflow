//! ANN/DNN: Artificial Neural Network for SDM.
//!
//! Simple feedforward neural network with backpropagation.
//! Supports configurable hidden layers (DNN when > 1 hidden layer).
//! Pure Rust, no external dependencies.

#![allow(dead_code, clippy::needless_range_loop)]

use crate::model_trait::*;
use serde::{Deserialize, Serialize};

/// ANN configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnConfig {
    /// Hidden layer sizes. [10] = single hidden layer (ANN), [64, 32] = DNN.
    pub hidden_layers: Vec<usize>,
    pub learning_rate: f64,
    pub epochs: usize,
    pub batch_size: usize,
    pub activation: Activation,
    pub seed: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Activation {
    ReLU,
    Sigmoid,
    Tanh,
}

impl Default for AnnConfig {
    fn default() -> Self {
        Self {
            hidden_layers: vec![10],
            learning_rate: 0.01,
            epochs: 200,
            batch_size: 32,
            activation: Activation::ReLU,
            seed: 42,
        }
    }
}

/// A single layer's weights and biases.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Layer {
    weights: Vec<Vec<f64>>, // [output_dim][input_dim]
    biases: Vec<f64>,       // [output_dim]
}

/// Trained ANN model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnModel {
    layers: Vec<Layer>,
    variable_names: Vec<String>,
    config_snapshot: AnnConfig,
}

impl AnnModel {
    pub fn new(config: &AnnConfig) -> Self {
        Self {
            layers: Vec::new(),
            variable_names: Vec::new(),
            config_snapshot: config.clone(),
        }
    }

    fn activate(x: f64, activation: &Activation) -> f64 {
        match activation {
            Activation::ReLU => x.max(0.0),
            Activation::Sigmoid => 1.0 / (1.0 + (-x).exp()),
            Activation::Tanh => x.tanh(),
        }
    }

    fn activate_derivative(output: f64, activation: &Activation) -> f64 {
        match activation {
            Activation::ReLU => {
                if output > 0.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Activation::Sigmoid => output * (1.0 - output),
            Activation::Tanh => 1.0 - output * output,
        }
    }

    fn forward(&self, input: &[f64]) -> (Vec<Vec<f64>>, Vec<f64>) {
        let mut activations = vec![input.to_vec()];
        let mut pre_activations = vec![input.to_vec()];

        let mut current = input.to_vec();
        for (i, layer) in self.layers.iter().enumerate() {
            let is_output = i == self.layers.len() - 1;
            let mut new_values = Vec::new();

            for j in 0..layer.biases.len() {
                let mut sum = layer.biases[j];
                for (k, &val) in current.iter().enumerate() {
                    sum += layer.weights[j][k] * val;
                }
                pre_activations.push(vec![sum]);

                if is_output {
                    // Output layer always uses sigmoid
                    new_values.push(Self::activate(sum, &Activation::Sigmoid));
                } else {
                    new_values.push(Self::activate(sum, &self.config_snapshot.activation));
                }
            }

            activations.push(new_values.clone());
            current = new_values;
        }

        (
            activations,
            pre_activations.iter().flatten().copied().collect(),
        )
    }
}

impl SdmModel for AnnModel {
    fn name(&self) -> &str {
        "ANN"
    }
    fn description(&self) -> &str {
        if self.config_snapshot.hidden_layers.len() > 1 {
            "Deep Neural Network"
        } else {
            "Artificial Neural Network"
        }
    }
    fn supports_gpu(&self) -> bool {
        false
    }

    fn train(&mut self, data: &TrainingData) -> Result<(), String> {
        let n = data.n_samples();
        let p = data.n_features();
        if n == 0 || p == 0 {
            return Err("Empty training data".to_string());
        }

        self.variable_names = data.variable_names.clone();
        let config = &self.config_snapshot;
        let mut rng = config.seed.max(1);

        // Build layer dimensions: [input, hidden1, hidden2, ..., output]
        let mut dims = vec![p];
        dims.extend_from_slice(&config.hidden_layers);
        dims.push(1); // binary output

        // Initialize weights (Xavier init)
        self.layers = Vec::new();
        for w in dims.windows(2) {
            let (input_dim, output_dim) = (w[0], w[1]);
            let scale = (2.0 / input_dim as f64).sqrt();
            let weights: Vec<Vec<f64>> = (0..output_dim)
                .map(|_| {
                    (0..input_dim)
                        .map(|_| (xorshift_double(&mut rng) - 0.5) * scale)
                        .collect()
                })
                .collect();
            let biases = vec![0.0; output_dim];
            self.layers.push(Layer { weights, biases });
        }

        // Training loop
        let mut indices: Vec<usize> = (0..n).collect();
        for epoch in 0..config.epochs {
            // Shuffle
            for i in (1..n).rev() {
                let j = (xorshift_u64(&mut rng) as usize) % (i + 1);
                indices.swap(i, j);
            }

            // Mini-batch SGD
            for batch_start in (0..n).step_by(config.batch_size) {
                let batch_end = (batch_start + config.batch_size).min(n);
                let batch = &indices[batch_start..batch_end];

                // Accumulate gradients
                let mut weight_grads: Vec<Vec<Vec<f64>>> = self
                    .layers
                    .iter()
                    .map(|l| l.weights.iter().map(|w| vec![0.0; w.len()]).collect())
                    .collect();
                let mut bias_grads: Vec<Vec<f64>> = self
                    .layers
                    .iter()
                    .map(|l| vec![0.0; l.biases.len()])
                    .collect();

                for &idx in batch {
                    let input = &data.features[idx];
                    let target = data.labels[idx];

                    // Forward
                    let (activations, _) = self.forward(input);
                    let output = *activations.last().unwrap().first().unwrap();
                    let error = output - target;

                    // Backward
                    let mut delta =
                        vec![error * Self::activate_derivative(output, &Activation::Sigmoid)];

                    for l in (0..self.layers.len()).rev() {
                        let prev_activation = &activations[l];

                        // Accumulate gradients for this layer
                        for j in 0..self.layers[l].biases.len() {
                            bias_grads[l][j] += delta[j];
                            for k in 0..prev_activation.len() {
                                weight_grads[l][j][k] += delta[j] * prev_activation[k];
                            }
                        }

                        // Propagate delta to previous layer
                        if l > 0 {
                            let mut new_delta = vec![0.0; prev_activation.len()];
                            for k in 0..prev_activation.len() {
                                for j in 0..self.layers[l].biases.len() {
                                    new_delta[k] += delta[j] * self.layers[l].weights[j][k];
                                }
                                let act_out = activations[l][k];
                                new_delta[k] *= Self::activate_derivative(
                                    act_out,
                                    &self.config_snapshot.activation,
                                );
                            }
                            delta = new_delta;
                        }
                    }
                }

                // Apply gradients
                let batch_size = batch.len() as f64;
                for l in 0..self.layers.len() {
                    for j in 0..self.layers[l].biases.len() {
                        self.layers[l].biases[j] -=
                            config.learning_rate * bias_grads[l][j] / batch_size;
                        for k in 0..self.layers[l].weights[j].len() {
                            self.layers[l].weights[j][k] -=
                                config.learning_rate * weight_grads[l][j][k] / batch_size;
                        }
                    }
                }
            }

            // Early stopping check every 50 epochs
            if epoch % 50 == 0 && epoch > 0 {
                let mut total_loss = 0.0f64;
                for i in 0..n {
                    let (_, _) = self.forward(&data.features[i]);
                    let pred = self.forward(&data.features[i]).0.last().unwrap()[0];
                    let target = data.labels[i];
                    total_loss -= target * pred.max(1e-10).ln()
                        + (1.0 - target) * (1.0 - pred).max(1e-10).ln();
                }
                let avg_loss = total_loss / n as f64;
                if avg_loss < 0.01 {
                    break;
                }
            }
        }

        Ok(())
    }

    fn predict(&self, features: &[Vec<f64>]) -> Result<Prediction, String> {
        let probability: Vec<f64> = features
            .iter()
            .map(|f| {
                let (activations, _) = self.forward(f);
                *activations.last().unwrap().first().unwrap()
            })
            .collect();
        Ok(Prediction {
            probability,
            binary: None,
        })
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
    fn test_ann_train_predict() {
        let data = make_data();
        let config = AnnConfig {
            epochs: 500,
            learning_rate: 0.05,
            ..Default::default()
        };
        let mut model = AnnModel::new(&config);
        model.train(&data).unwrap();

        let pred = model.predict(&data.features).unwrap();
        assert_eq!(pred.probability.len(), 8);
        // Should learn the pattern reasonably well
        for i in 0..4 {
            assert!(
                pred.probability[i] > 0.3,
                "Sample {} should be > 0.3, got {}",
                i,
                pred.probability[i]
            );
        }
    }

    #[test]
    fn test_ann_name() {
        let model = AnnModel::new(&AnnConfig::default());
        assert_eq!(model.name(), "ANN");

        let config = AnnConfig {
            hidden_layers: vec![64, 32],
            ..Default::default()
        };
        let model = AnnModel::new(&config);
        assert_eq!(model.description(), "Deep Neural Network");
    }

    #[test]
    fn test_ann_save_load() {
        let data = make_data();
        let mut model = AnnModel::new(&AnnConfig::default());
        model.train(&data).unwrap();

        let bytes = model.save().unwrap();
        let mut loaded = AnnModel::new(&AnnConfig::default());
        loaded.load(&bytes).unwrap();

        let p1 = model.predict(&data.features).unwrap();
        let p2 = loaded.predict(&data.features).unwrap();
        for (a, b) in p1.probability.iter().zip(p2.probability.iter()) {
            assert!((a - b).abs() < 1e-10);
        }
    }

    #[test]
    fn test_ann_dnn_config() {
        let config = AnnConfig {
            hidden_layers: vec![64, 32, 16],
            ..Default::default()
        };
        let model = AnnModel::new(&config);
        assert_eq!(model.description(), "Deep Neural Network");
        assert!(!model.supports_gpu());
    }
}
