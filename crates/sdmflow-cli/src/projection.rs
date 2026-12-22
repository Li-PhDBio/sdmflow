//! Raster projection: chunk-based prediction with resumable checkpoints.
//!
//! Reads raster chunks, applies model prediction, writes output.
//! Supports resumable operations via chunk-level checkpoints.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// Projection configuration.
#[derive(Debug, Clone)]
pub struct ProjectionConfig {
    /// Chunk size in pixels (rows × cols per chunk).
    pub chunk_rows: usize,
    pub chunk_cols: usize,
    /// Output path template.
    pub output_pattern: String,
    /// Whether to apply threshold and produce binary output.
    pub binary: bool,
    pub threshold: f64,
    /// Whether to clamp predictions to [0, 1].
    pub clamp: bool,
    /// Checkpoint directory for resumable projection.
    pub checkpoint_dir: String,
}

impl Default for ProjectionConfig {
    fn default() -> Self {
        Self {
            chunk_rows: 256,
            chunk_cols: 256,
            output_pattern: "projection_{scenario}_{model}.tif".to_string(),
            binary: false,
            threshold: 0.5,
            clamp: true,
            checkpoint_dir: "checkpoints/projection".to_string(),
        }
    }
}

/// Raster metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RasterMeta {
    pub width: usize,
    pub height: usize,
    pub n_bands: usize,
    pub crs: String,
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
    pub res_x: f64,
    pub res_y: f64,
    pub nodata: f64,
    pub variable_names: Vec<String>,
}

/// A chunk of raster data for processing.
#[derive(Debug, Clone)]
pub struct RasterChunk {
    /// Chunk coordinates in the raster grid.
    pub row_offset: usize,
    pub col_offset: usize,
    pub n_rows: usize,
    pub n_cols: usize,
    /// Data: [band][row][col].
    pub data: Vec<Vec<Vec<f64>>>,
    /// Valid mask (false = nodata in any band).
    pub mask: Vec<Vec<bool>>,
}

/// Chunk processing result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkResult {
    pub row_offset: usize,
    pub col_offset: usize,
    pub n_rows: usize,
    pub n_cols: usize,
    pub status: ChunkStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChunkStatus {
    Pending,
    Processing,
    Completed,
    Failed,
}

/// Generate chunk coordinates for a raster.
pub fn generate_chunks(
    width: usize,
    height: usize,
    chunk_rows: usize,
    chunk_cols: usize,
) -> Vec<(usize, usize, usize, usize)> {
    let mut chunks = Vec::new();

    let mut row = 0;
    while row < height {
        let n_rows = (height - row).min(chunk_rows);
        let mut col = 0;
        while col < width {
            let n_cols = (width - col).min(chunk_cols);
            chunks.push((row, col, n_rows, n_cols));
            col += chunk_cols;
        }
        row += chunk_rows;
    }

    chunks
}

/// Compute geographic coordinates for a chunk.
pub fn chunk_extent(
    raster_meta: &RasterMeta,
    row_offset: usize,
    col_offset: usize,
    n_rows: usize,
    n_cols: usize,
) -> (f64, f64, f64, f64) {
    let xmin = raster_meta.xmin + col_offset as f64 * raster_meta.res_x;
    let ymax = raster_meta.ymax - row_offset as f64 * raster_meta.res_y;
    let xmax = xmin + n_cols as f64 * raster_meta.res_x;
    let ymin = ymax - n_rows as f64 * raster_meta.res_y;
    (xmin, ymin, xmax, ymax)
}

/// Projection checkpoint for resumable operations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionCheckpoint {
    pub total_chunks: usize,
    pub completed_chunks: usize,
    pub failed_chunks: Vec<usize>,
    pub output_path: String,
    pub started_at: String,
    pub updated_at: String,
}

/// Generate a projection report.
pub fn projection_report(
    meta: &RasterMeta,
    config: &ProjectionConfig,
    n_models: usize,
    ensemble_method: &str,
) -> ProjectionReport {
    let chunks = generate_chunks(
        meta.width,
        meta.height,
        config.chunk_rows,
        config.chunk_cols,
    );
    let total_pixels = meta.width * meta.height;
    let chunk_count = chunks.len();

    ProjectionReport {
        raster_width: meta.width,
        raster_height: meta.height,
        total_pixels,
        chunk_count,
        chunk_size: (config.chunk_rows, config.chunk_cols),
        n_models,
        ensemble_method: ensemble_method.to_string(),
        output_pattern: config.output_pattern.clone(),
        estimated_memory_mb: estimate_memory_mb(meta, config),
    }
}

fn estimate_memory_mb(meta: &RasterMeta, config: &ProjectionConfig) -> f64 {
    let chunk_pixels = config.chunk_rows * config.chunk_cols;
    let bytes_per_pixel = meta.n_bands * 8 + 8; // f64 + mask
    let chunk_bytes = chunk_pixels * bytes_per_pixel;
    chunk_bytes as f64 / (1024.0 * 1024.0)
}

/// Projection report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionReport {
    pub raster_width: usize,
    pub raster_height: usize,
    pub total_pixels: usize,
    pub chunk_count: usize,
    pub chunk_size: (usize, usize),
    pub n_models: usize,
    pub ensemble_method: String,
    pub output_pattern: String,
    pub estimated_memory_mb: f64,
}

/// MESS (Multivariate Environmental Similarity Surface) computation.
///
/// For each projection pixel, MESS measures how similar the environmental
/// conditions are to the training range.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessResult {
    /// MESS values (negative = novel conditions).
    pub values: Vec<f64>,
    /// Per-variable contributions to MESS.
    pub variable_contributions: Vec<Vec<f64>>,
    /// Variable names.
    pub variable_names: Vec<String>,
}

/// Compute MESS for a set of projection pixels.
/// `training_ranges`: min/max per variable from training data.
/// `projection_values`: [pixel][variable].
pub fn compute_mess(
    training_ranges: &[(f64, f64)], // (min, max) per variable
    projection_values: &[Vec<f64>],
    variable_names: &[String],
) -> MessResult {
    let n_vars = training_ranges.len();
    let n_pixels = projection_values.len();

    let mut values = vec![f64::INFINITY; n_pixels];
    let mut variable_contributions = vec![vec![0.0; n_vars]; n_pixels];

    for j in 0..n_vars {
        let (train_min, train_max) = training_ranges[j];
        let train_range = train_max - train_min;

        for i in 0..n_pixels {
            let val = projection_values[i][j];

            // Similarity measure: how far from training range
            let similarity = if train_range > 0.0 {
                if val < train_min {
                    -100.0 * (train_min - val) / train_range
                } else if val > train_max {
                    -100.0 * (val - train_max) / train_range
                } else {
                    // Within range: compute percentile
                    let percentile = (val - train_min) / train_range;
                    let f = 2.0 * percentile - 1.0; // map to [-1, 1]
                    100.0 * (1.0 - f.abs()) // closer to center = higher similarity
                }
            } else {
                // Zero range: check if value matches
                if (val - train_min).abs() < 1e-10 {
                    100.0
                } else {
                    -100.0
                }
            };

            variable_contributions[i][j] = similarity;
            values[i] = values[i].min(similarity);
        }
    }

    MessResult {
        values,
        variable_contributions,
        variable_names: variable_names.to_vec(),
    }
}

/// ExDet (Extrapolation Detection) computation.
///
/// CombinesMESS with a univariate extrapolation measure.
pub fn compute_exdet(
    training_ranges: &[(f64, f64)],
    projection_values: &[Vec<f64>],
    variable_names: &[String],
) -> MessResult {
    // ExDet = min(MESS, -max_univariate_extrapolation)
    let mess = compute_mess(training_ranges, projection_values, variable_names);

    let n_vars = training_ranges.len();
    let n_pixels = projection_values.len();
    let mut exdet_values = mess.values.clone();

    for i in 0..n_pixels {
        let mut max_extrap = 0.0f64;

        for j in 0..n_vars {
            let (train_min, train_max) = training_ranges[j];
            let train_range = train_max - train_min;

            if train_range > 0.0 {
                let val = projection_values[i][j];
                let extrap = if val < train_min {
                    (train_min - val) / train_range
                } else if val > train_max {
                    (val - train_max) / train_range
                } else {
                    0.0
                };
                max_extrap = max_extrap.max(extrap);
            }
        }

        // ExDet: penalize only when extrapolation exists
        let univariate_penalty = if max_extrap > 0.0 {
            -max_extrap * 100.0
        } else {
            f64::INFINITY // no penalty within range
        };
        exdet_values[i] = mess.values[i].min(univariate_penalty);
    }

    MessResult {
        values: exdet_values,
        variable_contributions: mess.variable_contributions,
        variable_names: mess.variable_names,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_chunks() {
        let chunks = generate_chunks(1000, 500, 256, 256);
        // 500/256 = 2 rows, 1000/256 = 4 cols → 8 chunks
        assert_eq!(chunks.len(), 8);

        // First chunk: (0, 0, 256, 256)
        assert_eq!(chunks[0], (0, 0, 256, 256));

        // Last chunk: (256, 768, 244, 232)
        assert_eq!(chunks[7], (256, 768, 244, 232));
    }

    #[test]
    fn test_chunk_extent() {
        let meta = RasterMeta {
            width: 4320,
            height: 2160,
            n_bands: 1,
            crs: "EPSG:4326".to_string(),
            xmin: -180.0,
            ymin: -90.0,
            xmax: 180.0,
            ymax: 90.0,
            res_x: 360.0 / 4320.0,
            res_y: 180.0 / 2160.0,
            nodata: -9999.0,
            variable_names: vec!["bio1".to_string()],
        };

        let (xmin, ymin, xmax, ymax) = chunk_extent(&meta, 0, 0, 256, 256);
        assert!((xmin - (-180.0)).abs() < 0.01);
        assert!((ymax - 90.0).abs() < 0.01);
        assert!(xmax > xmin);
        assert!(ymin < ymax);
    }

    #[test]
    fn test_compute_mess() {
        let training_ranges = vec![(0.0, 10.0), (20.0, 30.0)];
        let variable_names = vec!["bio1".to_string(), "bio2".to_string()];

        let projection_values = vec![
            vec![5.0, 25.0],  // center of training range
            vec![0.0, 20.0],  // edge of training range
            vec![15.0, 35.0], // outside training range
        ];

        let mess = compute_mess(&training_ranges, &projection_values, &variable_names);

        // Pixel 0: center → high similarity
        assert!(mess.values[0] > 50.0);

        // Pixel 1: edge → moderate similarity
        assert!(mess.values[1] >= 0.0);

        // Pixel 2: outside → negative (novel)
        assert!(mess.values[2] < 0.0);
    }

    #[test]
    fn test_compute_exdet() {
        let training_ranges = vec![(0.0, 10.0), (20.0, 30.0)];
        let variable_names = vec!["bio1".to_string(), "bio2".to_string()];

        let projection_values = vec![
            vec![5.0, 25.0],  // within range
            vec![15.0, 35.0], // outside both
        ];

        let exdet = compute_exdet(&training_ranges, &projection_values, &variable_names);

        // Pixel 0: within range → positive
        assert!(exdet.values[0] > 0.0);

        // Pixel 2: outside → negative
        assert!(exdet.values[1] < 0.0);
    }

    #[test]
    fn test_projection_report() {
        let meta = RasterMeta {
            width: 4320,
            height: 2160,
            n_bands: 19,
            crs: "EPSG:4326".to_string(),
            xmin: -180.0,
            ymin: -90.0,
            xmax: 180.0,
            ymax: 90.0,
            res_x: 0.0833,
            res_y: 0.0833,
            nodata: -9999.0,
            variable_names: (0..19).map(|i| format!("bio{}", i + 1)).collect(),
        };

        let config = ProjectionConfig::default();
        let report = projection_report(&meta, &config, 3, "EMmean");

        assert_eq!(report.raster_width, 4320);
        assert_eq!(report.raster_height, 2160);
        assert_eq!(report.total_pixels, 4320 * 2160);
        assert!(report.estimated_memory_mb > 0.0);
    }

    #[test]
    fn test_empty_chunk_generation() {
        let chunks = generate_chunks(0, 0, 256, 256);
        assert!(chunks.is_empty());
    }

    #[test]
    fn test_single_pixel_raster() {
        let chunks = generate_chunks(1, 1, 256, 256);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0], (0, 0, 1, 1));
    }
}
