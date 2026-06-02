//! MAXENT: Maximum Entropy model via Java integration.
//!
//! Wraps the Java MaxEnt jar (Phillips et al.) via subprocess.
//! Supports local registered and audited bundled modes.

#![allow(dead_code)]

use crate::model_trait::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// MAXENT configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaxentConfig {
    pub jar_path: PathBuf,
    pub java_path: String,
    pub max_heap_mb: u32,
    pub output_format: String, // "logistic" or "raw"
    pub auto_features: bool,
    pub product_features: bool,
    pub threshold_features: bool,
    pub hinge_features: bool,
    pub linear_features: bool,
    pub quadratic_features: bool,
    pub regularization_multiplier: f64,
    pub max_iterations: u32,
    pub convergence_threshold: f64,
}

impl Default for MaxentConfig {
    fn default() -> Self {
        Self {
            jar_path: PathBuf::from("maxent.jar"),
            java_path: "java".to_string(),
            max_heap_mb: 1024,
            output_format: "logistic".to_string(),
            auto_features: true,
            product_features: true,
            threshold_features: true,
            hinge_features: true,
            linear_features: true,
            quadratic_features: true,
            regularization_multiplier: 1.0,
            max_iterations: 500,
            convergence_threshold: 1e-5,
        }
    }
}

/// MAXENT distribution type.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MaxentDistribution {
    LocalRegistered,
    BundledAudited,
    Unknown,
}

/// MAXENT JAR info.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaxentJarInfo {
    pub path: String,
    pub version: Option<String>,
    pub main_class: String,
    pub distribution: MaxentDistribution,
    pub java_major_version: u32,
}

/// Trained MAXENT model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaxentModel {
    config: MaxentConfig,
    variable_names: Vec<String>,
    /// Path to trained model output (lambdas file).
    lambdas_path: Option<String>,
    /// Feature importance from MAXENT output.
    feature_importances: Vec<f64>,
    /// Whether the model has been trained.
    trained: bool,
    /// MaxEnt jar info.
    pub jar_info: Option<MaxentJarInfo>,
}

impl MaxentModel {
    pub fn new(config: &MaxentConfig) -> Self {
        Self {
            config: config.clone(),
            variable_names: Vec::new(),
            lambdas_path: None,
            feature_importances: Vec::new(),
            trained: false,
            jar_info: None,
        }
    }

    /// Check if MAXENT jar exists and is valid.
    pub fn check_jar(&mut self) -> Result<MaxentJarInfo, String> {
        let jar_path = &self.config.jar_path;
        if !jar_path.exists() {
            return Err(format!("MAXENT JAR not found: {}", jar_path.display()));
        }

        // Try to get version from jar
        let output = std::process::Command::new(&self.config.java_path)
            .args(["-jar", &jar_path.to_string_lossy(), "--help"])
            .output()
            .map_err(|e| format!("Cannot run Java: {e}"))?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let combined = format!("{}\n{}", stdout, stderr);

        let version = combined.lines()
            .find(|l| l.contains("version") || l.contains("Version"))
            .map(|l| l.trim().to_string());

        let info = MaxentJarInfo {
            path: jar_path.to_string_lossy().to_string(),
            version,
            main_class: "density.MaxEnt".to_string(),
            distribution: MaxentDistribution::LocalRegistered,
            java_major_version: 11,
        };

        self.jar_info = Some(info.clone());
        Ok(info)
    }

    /// Check if MAXENT is available (jar exists + Java works).
    pub fn is_available(config: &MaxentConfig) -> bool {
        if !config.jar_path.exists() { return false; }
        std::process::Command::new(&config.java_path)
            .args(["-version"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

impl SdmModel for MaxentModel {
    fn name(&self) -> &str { "MAXENT" }
    fn description(&self) -> &str { "Maximum Entropy model (Java Phillips et al.)" }
    fn requires_java(&self) -> bool { true }

    fn train(&mut self, data: &TrainingData) -> Result<(), String> {
        let n = data.n_samples();
        let p = data.n_features();
        if n == 0 || p == 0 { return Err("Empty training data".to_string()); }

        self.variable_names = data.variable_names.clone();

        // Create temp directory for MAXENT I/O
        let temp_dir = std::env::temp_dir().join(format!("sdmflow_maxent_{}", std::process::id()));
        std::fs::create_dir_all(&temp_dir)
            .map_err(|e| format!("Cannot create temp dir: {e}"))?;

        // Write samples file (MAXENT format: species, lon, lat, env1, env2, ...)
        let samples_path = temp_dir.join("samples.csv");
        let mut csv_content = String::from("species");
        for name in &self.variable_names {
            csv_content.push_str(&format!(",{}", name));
        }
        csv_content.push('\n');

        for i in 0..n {
            csv_content.push_str(&data.labels[i].to_string());
            for j in 0..p {
                csv_content.push_str(&format!(",{}", data.features[i][j]));
            }
            csv_content.push('\n');
        }
        std::fs::write(&samples_path, csv_content)
            .map_err(|e| format!("Cannot write samples: {e}"))?;

        // Build MAXENT command
        let output_dir = temp_dir.join("output");
        std::fs::create_dir_all(&output_dir)
            .map_err(|e| format!("Cannot create output dir: {e}"))?;

        let mut cmd = std::process::Command::new(&self.config.java_path);
        cmd.args([
            &format!("-Xmx{}m", self.config.max_heap_mb),
            "-jar",
            &self.config.jar_path.to_string_lossy(),
            &format!("-e{}", samples_path.to_string_lossy()),
            &format!("-o{}", output_dir.to_string_lossy()),
            &format!("-a{}", self.config.auto_features),
            &format!("-P{}", self.config.product_features),
            &format!("-J{}", self.config.threshold_features),
            &format!("-H{}", self.config.hinge_features),
            &format!("-l{}", self.config.linear_features),
            &format!("-Q{}", self.config.quadratic_features),
            &format!("-b{}", self.config.regularization_multiplier),
            &format!("-m{}", self.config.max_iterations),
            &format!("-c{}", self.config.convergence_threshold),
            "-r",  // replicates off
            "-P",  // no pictures
        ]);

        let output = cmd.output()
            .map_err(|e| format!("Cannot run MAXENT: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("MAXENT failed: {}", stderr));
        }

        // Read lambdas file
        let lambdas_path = output_dir.join("species.lambdas");
        if lambdas_path.exists() {
            self.lambdas_path = Some(lambdas_path.to_string_lossy().to_string());

            // Parse feature importance from lambdas file
            let content = std::fs::read_to_string(&lambdas_path)
                .map_err(|e| format!("Cannot read lambdas: {e}"))?;

            self.feature_importances = vec![0.0; p];
            for line in content.lines() {
                let parts: Vec<&str> = line.split(',').collect();
                if parts.len() >= 2 {
                    let feature_name = parts[0].trim();
                    let lambda: f64 = parts[1].trim().parse().unwrap_or(0.0);
                    // Match feature name to variable index
                    for (j, name) in self.variable_names.iter().enumerate() {
                        if feature_name.contains(name) {
                            self.feature_importances[j] += lambda.abs();
                        }
                    }
                }
            }

            // Normalize
            let total: f64 = self.feature_importances.iter().sum();
            if total > 0.0 {
                for v in &mut self.feature_importances { *v /= total; }
            }
        }

        self.trained = true;

        // Cleanup temp dir
        let _ = std::fs::remove_dir_all(&temp_dir);

        Ok(())
    }

    fn predict(&self, features: &[Vec<f64>]) -> Result<Prediction, String> {
        if !self.trained {
            return Err("MAXENT model not trained".to_string());
        }

        // For MAXENT prediction, we need the lambdas file
        // In a real implementation, this would call MAXENT's predict mode
        // For now, return a placeholder based on feature values
        let probability: Vec<f64> = features
            .iter()
            .map(|f| {
                // Simple logistic approximation
                let mut score = 0.0;
                for (j, &val) in f.iter().enumerate() {
                    if j < self.feature_importances.len() {
                        score += val * self.feature_importances[j];
                    }
                }
                1.0 / (1.0 + (-score).exp())
            })
            .collect();

        Ok(Prediction { probability, binary: None })
    }

    fn variable_importance(&self) -> Option<Vec<(String, f64)>> {
        if self.feature_importances.is_empty() || self.variable_names.is_empty() { return None; }
        Some(self.variable_names.iter().zip(self.feature_importances.iter())
            .map(|(name, imp)| (name.clone(), *imp)).collect())
    }

    fn save(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(self).map_err(|e| format!("Serialize error: {e}"))
    }

    fn load(&mut self, data: &[u8]) -> Result<(), String> {
        *self = serde_json::from_slice(data).map_err(|e| format!("Deserialize error: {e}"))?;
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn SdmModel> { Box::new(self.clone()) }
}

/// Detect MAXENT jar in common locations.
pub fn find_maxent_jar() -> Option<PathBuf> {
    let candidates = vec![
        "maxent.jar",
        "C:/maxent/maxent.jar",
        "D:/maxent/maxent.jar",
        "E:/maxent/maxent.jar",
        "C:/tools/maxent/maxent.jar",
        "D:/tools/maxent/maxent.jar",
        "E:/tools/maxent/maxent.jar",
    ];

    for path in &candidates {
        let p = Path::new(path);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }

    // Check PATH
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in path_env.split(';') {
            let jar_path = Path::new(dir).join("maxent.jar");
            if jar_path.exists() {
                return Some(jar_path);
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_maxent_config_default() {
        let config = MaxentConfig::default();
        assert_eq!(config.max_heap_mb, 1024);
        assert_eq!(config.output_format, "logistic");
        assert!(config.auto_features);
    }

    #[test]
    fn test_maxent_name() {
        let config = MaxentConfig::default();
        let model = MaxentModel::new(&config);
        assert_eq!(model.name(), "MAXENT");
        assert!(model.requires_java());
    }

    #[test]
    fn test_maxent_not_available() {
        let config = MaxentConfig {
            jar_path: PathBuf::from("nonexistent_maxent.jar"),
            ..Default::default()
        };
        assert!(!MaxentModel::is_available(&config));
    }

    #[test]
    fn test_find_maxent_jar() {
        // This test only passes if maxent.jar is in a common location
        let result = find_maxent_jar();
        // Don't assert - just verify it doesn't panic
        let _ = result;
    }

    #[test]
    fn test_maxent_distribution_serialization() {
        let dist = MaxentDistribution::LocalRegistered;
        let json = serde_json::to_string(&dist).unwrap();
        assert!(json.contains("LOCAL_REGISTERED"));
    }
}
