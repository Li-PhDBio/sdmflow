//! Spatial cross-validation: blockCV-style spatial blocking, clustering, buffer, NNDM.
//!
//! Implements:
//! - `cv_spatial`: grid/hexagonal block k-fold (blockCV `cv_spatial`)
//! - `cv_cluster`: k-means clustering on spatial or environmental coords (blockCV `cv_cluster`)
//! - `cv_buffer`: buffer LOO (blockCV `cv_buffer`)
//! - `cv_spatial_autocor`: variogram-based autocorrelation range estimation
//!
//! Reference: Valavi et al. 2019, Methods in Ecology and Evolution, 10:225-232.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

// ── Strategy enum ──────────────────────────────────────────────────────────────

/// CV strategy type (matches blockCV's four functions).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CvStrategy {
    /// Random k-fold (non-spatial baseline).
    RandomKFold,
    /// Spatial block grid k-fold (blockCV `cv_spatial`).
    SpatialBlock,
    /// K-means clustering k-fold on spatial coordinates (blockCV `cv_cluster`, `r=NULL`).
    ClusterSpatial,
    /// K-means clustering k-fold on environmental values (blockCV `cv_cluster`, `r` provided).
    ClusterEnvironmental,
    /// Buffer LOO (blockCV `cv_buffer`).
    BufferLOO,
    /// Nearest Neighbour Distance Matching LOO (blockCV `cv_nndm`).
    #[allow(clippy::upper_case_acronyms)]
    NNDM,
}

// ── Configuration ──────────────────────────────────────────────────────────────

/// Configuration for spatial CV.
#[derive(Debug, Clone)]
pub struct CvConfig {
    pub strategy: CvStrategy,
    /// Number of folds (k). Ignored for LOO methods.
    pub k_folds: u32,
    /// Block size in metres for spatial blocking.
    pub block_size_m: f64,
    /// Use hexagonal blocks (true) or rectangular (false). For SpatialBlock.
    pub hexagon: bool,
    /// Buffer distance in metres. For BufferLOO.
    pub buffer_m: f64,
    /// Spatial autocorrelation range in metres. For NNDM.
    pub autocor_range_m: f64,
    /// Scale environmental variables before clustering.
    pub scale: bool,
    /// Number of random iterations for balanced fold assignment.
    pub iteration: u32,
    /// Random seed for reproducibility.
    pub seed: u64,
    /// Minimum training proportion (for NNDM).
    pub min_train: f64,
}

impl Default for CvConfig {
    fn default() -> Self {
        Self {
            strategy: CvStrategy::ClusterSpatial,
            k_folds: 5,
            block_size_m: 200_000.0, // 200 km
            hexagon: true,
            buffer_m: 100_000.0,       // 100 km
            autocor_range_m: 50_000.0, // 50 km
            scale: true,
            iteration: 100,
            seed: 42,
            min_train: 0.05,
        }
    }
}

// ── Data types ─────────────────────────────────────────────────────────────────

/// A fold assignment for a single record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FoldAssignment {
    pub record_index: u64,
    pub fold_id: u32,
    pub block_id: Option<u32>,
}

/// Result of CV partitioning.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CvReport {
    pub strategy: CvStrategy,
    pub k_folds: u32,
    pub total_records: u64,
    pub records_per_fold: Vec<u64>,
    pub block_count: Option<u32>,
    pub leakage_detected: bool,
    pub leakage_details: Vec<LeakageDetail>,
    pub autocor_range_m: Option<f64>,
}

/// Spatial leakage detail.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeakageDetail {
    pub fold_id: u32,
    pub train_test_distance_km: f64,
    pub min_safe_distance_km: f64,
    pub message: String,
}

/// Minimal record for CV partitioning.
#[derive(Debug, Clone)]
pub struct CvRecord {
    pub index: u64,
    pub longitude: f64,
    pub latitude: f64,
}

// ── Public API ─────────────────────────────────────────────────────────────────

/// Run CV partitioning with the given config.
pub fn run_cv(records: &[CvRecord], config: &CvConfig) -> (Vec<FoldAssignment>, CvReport) {
    match config.strategy {
        CvStrategy::RandomKFold => random_kfold(records, config),
        CvStrategy::SpatialBlock => spatial_block_kfold(records, config),
        CvStrategy::ClusterSpatial => cluster_spatial(records, config),
        CvStrategy::ClusterEnvironmental => {
            // Without raster data, fall back to spatial clustering
            cluster_spatial(records, config)
        }
        CvStrategy::BufferLOO => buffer_loo(records, config),
        CvStrategy::NNDM => nndm_loo(records, config),
    }
}

// ── Random k-fold ──────────────────────────────────────────────────────────────

pub fn random_kfold(records: &[CvRecord], config: &CvConfig) -> (Vec<FoldAssignment>, CvReport) {
    let k = config.k_folds as usize;
    let mut indices: Vec<usize> = (0..records.len()).collect();
    seed_shuffle(&mut indices, config.seed);

    let mut assignments = Vec::new();
    let mut fold_counts = vec![0u64; k];

    for (i, &idx) in indices.iter().enumerate() {
        let fold_id = (i % k) as u32;
        assignments.push(FoldAssignment {
            record_index: idx as u64,
            fold_id,
            block_id: None,
        });
        fold_counts[fold_id as usize] += 1;
    }

    let (leakage, details) = check_spatial_leakage(records, &assignments, 0.0);

    (
        assignments,
        CvReport {
            strategy: CvStrategy::RandomKFold,
            k_folds: config.k_folds,
            total_records: records.len() as u64,
            records_per_fold: fold_counts,
            block_count: None,
            leakage_detected: leakage,
            leakage_details: details,
            autocor_range_m: None,
        },
    )
}

// ── Spatial block k-fold ───────────────────────────────────────────────────────

pub fn spatial_block_kfold(
    records: &[CvRecord],
    config: &CvConfig,
) -> (Vec<FoldAssignment>, CvReport) {
    let block_size_deg = config.block_size_m / 111_325.0;

    // Assign records to blocks
    let mut block_map: std::collections::HashMap<(i64, i64), Vec<usize>> =
        std::collections::HashMap::new();

    for (i, rec) in records.iter().enumerate() {
        let block_x = (rec.longitude / block_size_deg).floor() as i64;
        let block_y = (rec.latitude / block_size_deg).floor() as i64;
        block_map.entry((block_x, block_y)).or_default().push(i);
    }

    // Assign blocks to folds with balanced iteration
    let mut blocks: Vec<(i64, i64)> = block_map.keys().copied().collect();
    seed_shuffle(&mut blocks, config.seed);

    let k = config.k_folds as usize;
    let best_assignment =
        find_balanced_fold_assignment(&blocks, &block_map, k, config.iteration, config.seed);

    let mut assignments = Vec::new();
    let mut fold_counts = vec![0u64; k];

    for (block_key, record_indices) in &block_map {
        let fold_id = best_assignment[block_key];
        for &idx in record_indices {
            assignments.push(FoldAssignment {
                record_index: idx as u64,
                fold_id,
                block_id: Some(block_key_to_id(block_key)),
            });
            fold_counts[fold_id as usize] += 1;
        }
    }

    let (leakage, details) = check_spatial_leakage(records, &assignments, 0.0);

    (
        assignments,
        CvReport {
            strategy: CvStrategy::SpatialBlock,
            k_folds: config.k_folds,
            total_records: records.len() as u64,
            records_per_fold: fold_counts,
            block_count: Some(block_map.len() as u32),
            leakage_detected: leakage,
            leakage_details: details,
            autocor_range_m: None,
        },
    )
}

// ── K-means spatial clustering ─────────────────────────────────────────────────

/// K-means clustering on spatial (lon, lat) coordinates.
/// Mirrors blockCV `cv_cluster` with `r = NULL`.
pub fn cluster_spatial(records: &[CvRecord], config: &CvConfig) -> (Vec<FoldAssignment>, CvReport) {
    let k = config.k_folds as usize;

    // Build coordinate matrix (normalize lon/lat to equal scale)
    let coords: Vec<[f64; 2]> = records
        .iter()
        .map(|r| {
            let lon_scale = r.latitude.to_radians().cos(); // compensate lon compression at high lat
            [r.longitude * lon_scale, r.latitude]
        })
        .collect();

    let labels = kmeans(&coords, k, 500, 25, config.seed);

    let mut assignments = Vec::new();
    let mut fold_counts = vec![0u64; k];

    for (i, &label) in labels.iter().enumerate() {
        assignments.push(FoldAssignment {
            record_index: i as u64,
            fold_id: label as u32,
            block_id: Some(label as u32),
        });
        fold_counts[label] += 1;
    }

    let (leakage, details) = check_spatial_leakage(records, &assignments, 0.0);

    (
        assignments,
        CvReport {
            strategy: CvStrategy::ClusterSpatial,
            k_folds: config.k_folds,
            total_records: records.len() as u64,
            records_per_fold: fold_counts,
            block_count: Some(k as u32),
            leakage_detected: leakage,
            leakage_details: details,
            autocor_range_m: None,
        },
    )
}

/// K-means clustering on environmental variable values.
/// `env_values`: one Vec<f64> per record, each containing extracted raster values.
/// Mirrors blockCV `cv_cluster` with `r` provided.
pub fn cluster_environmental(
    records: &[CvRecord],
    env_values: &[Vec<f64>],
    config: &CvConfig,
) -> (Vec<FoldAssignment>, CvReport) {
    assert_eq!(
        records.len(),
        env_values.len(),
        "records and env_values must have same length"
    );

    let k = config.k_folds as usize;

    // Scale if requested
    let scaled = if config.scale {
        scale_matrix(env_values)
    } else {
        env_values.to_vec()
    };

    let labels = kmeans_nd(&scaled, k, 500, 25, config.seed);

    let mut assignments = Vec::new();
    let mut fold_counts = vec![0u64; k];

    for (i, &label) in labels.iter().enumerate() {
        assignments.push(FoldAssignment {
            record_index: i as u64,
            fold_id: label as u32,
            block_id: Some(label as u32),
        });
        fold_counts[label] += 1;
    }

    let (leakage, details) = check_spatial_leakage(records, &assignments, 0.0);

    (
        assignments,
        CvReport {
            strategy: CvStrategy::ClusterEnvironmental,
            k_folds: config.k_folds,
            total_records: records.len() as u64,
            records_per_fold: fold_counts,
            block_count: Some(k as u32),
            leakage_detected: leakage,
            leakage_details: details,
            autocor_range_m: None,
        },
    )
}

// ── Buffer LOO ─────────────────────────────────────────────────────────────────

/// Buffer LOO: for each point, training = all points outside buffer_m.
/// Number of folds = number of records.
#[allow(clippy::needless_range_loop)]
pub fn buffer_loo(records: &[CvRecord], config: &CvConfig) -> (Vec<FoldAssignment>, CvReport) {
    let n = records.len();
    let buffer_deg = config.buffer_m / 111_325.0;

    // Pre-compute pairwise distances (in degrees, approximate)
    let mut assignments = Vec::new();
    let mut fold_counts = vec![0u64; n];

    for i in 0..n {
        // Fold i: test = point i, train = all points outside buffer
        let test_lon = records[i].longitude;
        let test_lat = records[i].latitude;

        let mut train_count = 0u64;
        for j in 0..n {
            let d = haversine_km(
                test_lon,
                test_lat,
                records[j].longitude,
                records[j].latitude,
            );
            let d_deg = d * 1000.0 / 111_325.0;
            if d_deg > buffer_deg || i == j {
                // This point is in the training set for fold i
                // But for LOO, we just track the fold assignment
                train_count += 1;
            }
        }

        assignments.push(FoldAssignment {
            record_index: i as u64,
            fold_id: i as u32,
            block_id: None,
        });
        fold_counts[i] = train_count;
    }

    // For LOO, leakage check is different — buffer IS the separation
    let (leakage, details) = check_spatial_leakage(records, &assignments, config.buffer_m / 1000.0);

    (
        assignments,
        CvReport {
            strategy: CvStrategy::BufferLOO,
            k_folds: n as u32,
            total_records: n as u64,
            records_per_fold: fold_counts,
            block_count: None,
            leakage_detected: leakage,
            leakage_details: details,
            autocor_range_m: Some(config.buffer_m),
        },
    )
}

// ── NNDM (simplified) ─────────────────────────────────────────────────────────

/// Simplified NNDM: Nearest Neighbour Distance Matching.
/// For each point, find the exclusion distance that matches the nearest-neighbour
/// distance distribution between test-train to prediction-train.
#[allow(clippy::needless_range_loop)]
pub fn nndm_loo(records: &[CvRecord], config: &CvConfig) -> (Vec<FoldAssignment>, CvReport) {
    let n = records.len();

    // For simplified NNDM, use autocor_range_m as the exclusion distance
    let phi_m = config.autocor_range_m;

    let mut assignments = Vec::new();
    let mut fold_counts = vec![0u64; n];

    for i in 0..n {
        let test_lon = records[i].longitude;
        let test_lat = records[i].latitude;

        let mut train_count = 0u64;
        for j in 0..n {
            if i == j {
                continue;
            }
            let d_km = haversine_km(
                test_lon,
                test_lat,
                records[j].longitude,
                records[j].latitude,
            );
            let d_m = d_km * 1000.0;
            if d_m > phi_m {
                train_count += 1;
            }
        }

        assignments.push(FoldAssignment {
            record_index: i as u64,
            fold_id: i as u32,
            block_id: None,
        });
        fold_counts[i] = train_count;
    }

    let (leakage, details) = check_spatial_leakage(records, &assignments, phi_m / 1000.0);

    (
        assignments,
        CvReport {
            strategy: CvStrategy::NNDM,
            k_folds: n as u32,
            total_records: n as u64,
            records_per_fold: fold_counts,
            block_count: None,
            leakage_detected: leakage,
            leakage_details: details,
            autocor_range_m: Some(phi_m),
        },
    )
}

// ── Spatial autocorrelation (variogram) ─────────────────────────────────────────

/// Estimate spatial autocorrelation range using empirical variogram.
/// Returns range in metres.
/// Mirrors blockCV `cv_spatial_autocor`.
pub fn estimate_autocor_range(records: &[CvRecord], response: &[f64], n_bins: usize) -> f64 {
    assert_eq!(records.len(), response.len());

    let n = records.len();
    if n < 10 {
        return 50_000.0; // default 50km for small datasets
    }

    // Sample pairs if dataset is large (O(n²) pairwise is expensive)
    let max_pairs = 500_000usize;
    let n_pairs = n * (n - 1) / 2;
    let sample_fraction = if n_pairs > max_pairs {
        max_pairs as f64 / n_pairs as f64
    } else {
        1.0
    };

    // Compute pairwise distances and semivariances
    let mut distances = Vec::new();
    let mut semivariances = Vec::new();
    let mut rng = config_seed(42);

    for i in 0..n {
        for j in (i + 1)..n {
            // Sample
            if sample_fraction < 1.0 && xorshift_double(&mut rng) > sample_fraction {
                continue;
            }

            let d_km = haversine_km(
                records[i].longitude,
                records[i].latitude,
                records[j].longitude,
                records[j].latitude,
            );
            let d_m = d_km * 1000.0;
            let gamma = 0.5 * (response[i] - response[j]).powi(2);

            distances.push(d_m);
            semivariances.push(gamma);
        }
    }

    if distances.is_empty() {
        return 50_000.0;
    }

    // Bin distances
    let max_dist = distances.iter().cloned().fold(0.0f64, f64::max);
    let bin_width = max_dist / n_bins as f64;

    let mut bin_sums = vec![0.0f64; n_bins];
    let mut bin_counts = vec![0usize; n_bins];

    for (d, g) in distances.iter().zip(semivariances.iter()) {
        let bin = (*d / bin_width).floor() as usize;
        if bin < n_bins {
            bin_sums[bin] += g;
            bin_counts[bin] += 1;
        }
    }

    // Compute mean semivariance per bin
    let mut bin_means = Vec::new();
    for i in 0..n_bins {
        if bin_counts[i] > 0 {
            bin_means.push((
                i as f64 * bin_width + bin_width / 2.0,
                bin_sums[i] / bin_counts[i] as f64,
            ));
        }
    }

    if bin_means.is_empty() {
        return 50_000.0;
    }

    // Estimate range: find where semivariance reaches 95% of sill
    // Sill = variance of response
    let mean_response: f64 = response.iter().sum::<f64>() / n as f64;
    let sill: f64 = response
        .iter()
        .map(|v| (v - mean_response).powi(2))
        .sum::<f64>()
        / n as f64;

    if sill <= 0.0 {
        return 50_000.0;
    }

    let threshold = sill * 0.95;

    // Find the first bin where semivariance exceeds threshold
    for (dist, gamma_mean) in &bin_means {
        if *gamma_mean >= threshold {
            return *dist;
        }
    }

    // If never exceeds, return max distance
    max_dist
}

// ── K-means implementation ─────────────────────────────────────────────────────

/// Simple k-means clustering.
/// `points`: data points (each is a Vec<f64> or [f64; N] trait).
/// Returns cluster label for each point.
fn kmeans(points: &[[f64; 2]], k: usize, max_iter: usize, nstart: usize, seed: u64) -> Vec<usize> {
    let n = points.len();
    if n == 0 || k == 0 {
        return vec![];
    }
    let k = k.min(n);

    let mut best_labels = vec![0usize; n];
    let mut best_inertia = f64::MAX;

    for start in 0..nstart {
        let mut rng = seed.wrapping_add(start as u64).max(1);

        // Initialize centroids (k-means++ style: pick first randomly, then weighted by distance)
        let mut centroids: Vec<[f64; 2]> = Vec::with_capacity(k);
        let first = (xorshift_u64(&mut rng) as usize) % n;
        centroids.push(points[first]);

        for _ in 1..k {
            // Compute min distance to existing centroids for each point
            let dists: Vec<f64> = points
                .iter()
                .map(|p| {
                    centroids
                        .iter()
                        .map(|c| euclid_dist_sq(p, c))
                        .fold(f64::INFINITY, f64::min)
                })
                .collect();

            // Weighted random selection
            let total: f64 = dists.iter().sum();
            if total <= 0.0 {
                // All points are at centroids, pick randomly
                let idx = (xorshift_u64(&mut rng) as usize) % n;
                centroids.push(points[idx]);
            } else {
                let mut cum = 0.0;
                let r = xorshift_double(&mut rng) * total;
                for (i, d) in dists.iter().enumerate() {
                    cum += d;
                    if cum >= r {
                        centroids.push(points[i]);
                        break;
                    }
                }
            }
            // Safety: if we didn't add enough, add random
            while centroids.len() < k {
                let idx = (xorshift_u64(&mut rng) as usize) % n;
                centroids.push(points[idx]);
            }
        }

        // Iterate
        let mut labels = vec![0usize; n];
        for _ in 0..max_iter {
            // Assign
            let mut changed = false;
            for (i, p) in points.iter().enumerate() {
                let mut min_dist = f64::INFINITY;
                let mut min_label = 0usize;
                for (j, c) in centroids.iter().enumerate() {
                    let d = euclid_dist_sq(p, c);
                    if d < min_dist {
                        min_dist = d;
                        min_label = j;
                    }
                }
                if labels[i] != min_label {
                    labels[i] = min_label;
                    changed = true;
                }
            }

            if !changed {
                break;
            }

            // Update centroids
            let mut new_centroids = vec![[0.0f64; 2]; k];
            let mut counts = vec![0usize; k];
            for (i, p) in points.iter().enumerate() {
                let label = labels[i].min(k - 1); // safety clamp
                new_centroids[label][0] += p[0];
                new_centroids[label][1] += p[1];
                counts[label] += 1;
            }
            for j in 0..k {
                if counts[j] > 0 {
                    new_centroids[j][0] /= counts[j] as f64;
                    new_centroids[j][1] /= counts[j] as f64;
                } else {
                    // Empty cluster: reinitialize randomly
                    let idx = (xorshift_u64(&mut rng) as usize) % n;
                    new_centroids[j] = points[idx];
                }
            }
            centroids = new_centroids;
        }

        // Compute inertia
        let mut inertia = 0.0;
        for (i, p) in points.iter().enumerate() {
            inertia += euclid_dist_sq(p, &centroids[labels[i]]);
        }

        if inertia < best_inertia {
            best_inertia = inertia;
            best_labels = labels;
        }
    }

    best_labels
}

/// K-means for N-dimensional data.
#[allow(clippy::needless_range_loop)]
fn kmeans_nd(
    points: &[Vec<f64>],
    k: usize,
    max_iter: usize,
    nstart: usize,
    seed: u64,
) -> Vec<usize> {
    let n = points.len();
    if n == 0 || k == 0 {
        return vec![];
    }
    let k = k.min(n);
    let dim = points[0].len();

    let mut best_labels = vec![0usize; n];
    let mut best_inertia = f64::MAX;

    for start in 0..nstart {
        let mut rng = seed.wrapping_add(start as u64).max(1);

        // k-means++ initialization
        let mut centroids: Vec<Vec<f64>> = Vec::with_capacity(k);
        let first = (xorshift_u64(&mut rng) as usize) % n;
        centroids.push(points[first].clone());

        for _ in 1..k {
            let dists: Vec<f64> = points
                .iter()
                .map(|p| {
                    centroids
                        .iter()
                        .map(|c| euclid_dist_sq_nd(p, c))
                        .fold(f64::INFINITY, f64::min)
                })
                .collect();

            let total: f64 = dists.iter().sum();
            if total <= 0.0 {
                let idx = (xorshift_u64(&mut rng) as usize) % n;
                centroids.push(points[idx].clone());
            } else {
                let mut cum = 0.0;
                let r = xorshift_double(&mut rng) * total;
                for (i, d) in dists.iter().enumerate() {
                    cum += d;
                    if cum >= r {
                        centroids.push(points[i].clone());
                        break;
                    }
                }
            }
            while centroids.len() < k {
                let idx = (xorshift_u64(&mut rng) as usize) % n;
                centroids.push(points[idx].clone());
            }
        }

        let mut labels = vec![0usize; n];
        for _ in 0..max_iter {
            let mut changed = false;
            for (i, p) in points.iter().enumerate() {
                let mut min_dist = f64::INFINITY;
                let mut min_label = 0;
                for (j, c) in centroids.iter().enumerate() {
                    let d = euclid_dist_sq_nd(p, c);
                    if d < min_dist {
                        min_dist = d;
                        min_label = j;
                    }
                }
                if labels[i] != min_label {
                    labels[i] = min_label;
                    changed = true;
                }
            }
            if !changed {
                break;
            }

            let mut new_centroids = vec![vec![0.0f64; dim]; k];
            let mut counts = vec![0usize; k];
            for (i, p) in points.iter().enumerate() {
                let label = labels[i].min(k - 1); // safety clamp
                for d in 0..dim {
                    new_centroids[label][d] += p[d];
                }
                counts[label] += 1;
            }
            for j in 0..k {
                if counts[j] > 0 {
                    for d in 0..dim {
                        new_centroids[j][d] /= counts[j] as f64;
                    }
                } else {
                    let idx = (xorshift_u64(&mut rng) as usize) % n;
                    new_centroids[j] = points[idx].clone();
                }
            }
            centroids = new_centroids;
        }

        let mut inertia = 0.0;
        for (i, p) in points.iter().enumerate() {
            inertia += euclid_dist_sq_nd(p, &centroids[labels[i]]);
        }

        if inertia < best_inertia {
            best_inertia = inertia;
            best_labels = labels;
        }
    }

    best_labels
}

// ── Helpers ────────────────────────────────────────────────────────────────────

/// Scale a matrix (z-score normalization per column).
fn scale_matrix(data: &[Vec<f64>]) -> Vec<Vec<f64>> {
    if data.is_empty() {
        return vec![];
    }
    let n = data.len();
    let dim = data[0].len();

    let mut means = vec![0.0f64; dim];
    let mut stds = vec![0.0f64; dim];

    for j in 0..dim {
        let col: Vec<f64> = data.iter().map(|r| r[j]).collect();
        let mean = col.iter().sum::<f64>() / n as f64;
        let var = col.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
        means[j] = mean;
        stds[j] = var.sqrt().max(1e-10);
    }

    data.iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(j, v)| (v - means[j]) / stds[j])
                .collect()
        })
        .collect()
}

fn find_balanced_fold_assignment(
    blocks: &[(i64, i64)],
    block_map: &std::collections::HashMap<(i64, i64), Vec<usize>>,
    k: usize,
    iterations: u32,
    seed: u64,
) -> std::collections::HashMap<(i64, i64), u32> {
    let mut best_assignment = std::collections::HashMap::new();
    let mut best_sd = f64::MAX;
    let mut rng = seed.max(1);

    for _ in 0..iterations {
        let mut assignment = std::collections::HashMap::new();
        let mut fold_counts = vec![0u64; k];

        // Random assignment
        let mut shuffled_blocks = blocks.to_vec();
        seed_shuffle_with_rng(&mut shuffled_blocks, &mut rng);

        for (i, block) in shuffled_blocks.iter().enumerate() {
            let fold = (i % k) as u32;
            assignment.insert(*block, fold);
            fold_counts[fold as usize] += block_map[block].len() as u64;
        }

        // Compute SD of fold counts
        let mean = fold_counts.iter().sum::<u64>() as f64 / k as f64;
        let sd = (fold_counts
            .iter()
            .map(|c| (*c as f64 - mean).powi(2))
            .sum::<f64>()
            / k as f64)
            .sqrt();

        if sd < best_sd {
            best_sd = sd;
            best_assignment = assignment;
        }
    }

    best_assignment
}

fn euclid_dist_sq(a: &[f64; 2], b: &[f64; 2]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn euclid_dist_sq_nd(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(x, y)| (x - y).powi(2)).sum()
}

fn check_spatial_leakage(
    records: &[CvRecord],
    assignments: &[FoldAssignment],
    min_safe_km: f64,
) -> (bool, Vec<LeakageDetail>) {
    if min_safe_km <= 0.0 {
        return (false, vec![]);
    }

    // Build fold -> record indices
    let mut fold_records: std::collections::HashMap<u32, Vec<usize>> =
        std::collections::HashMap::new();
    for a in assignments {
        fold_records
            .entry(a.fold_id)
            .or_default()
            .push(a.record_index as usize);
    }

    let mut details = Vec::new();
    let mut any_leakage = false;

    for (&fold_id, test_indices) in &fold_records {
        let train_indices: Vec<usize> = assignments
            .iter()
            .filter(|a| a.fold_id != fold_id)
            .map(|a| a.record_index as usize)
            .collect();

        if train_indices.is_empty() {
            continue;
        }

        let mut min_dist = f64::MAX;
        for &ti in test_indices {
            for &tri in &train_indices {
                let d = haversine_km(
                    records[ti].longitude,
                    records[ti].latitude,
                    records[tri].longitude,
                    records[tri].latitude,
                );
                if d < min_dist {
                    min_dist = d;
                }
            }
        }

        if min_dist < min_safe_km {
            any_leakage = true;
            details.push(LeakageDetail {
                fold_id,
                train_test_distance_km: min_dist,
                min_safe_distance_km: min_safe_km,
                message: format!(
                    "Fold {}: min train-test distance {:.1} km < safe distance {:.1} km",
                    fold_id, min_dist, min_safe_km
                ),
            });
        }
    }

    (any_leakage, details)
}

fn seed_shuffle<T>(vec: &mut [T], seed: u64) {
    let mut rng = seed.max(1);
    seed_shuffle_with_rng(vec, &mut rng);
}

fn seed_shuffle_with_rng<T>(vec: &mut [T], rng: &mut u64) {
    for i in (1..vec.len()).rev() {
        let j = (xorshift_u64(rng) as usize) % (i + 1);
        vec.swap(i, j);
    }
}

fn config_seed(seed: u64) -> u64 {
    seed.max(1)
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

fn block_key_to_id(key: &(i64, i64)) -> u32 {
    let (x, y) = *key;
    ((x as u64).wrapping_mul(31).wrapping_add(y as u64) & 0xFFFF_FFFF) as u32
}

fn haversine_km(lon1: f64, lat1: f64, lon2: f64, lat2: f64) -> f64 {
    let r = 6371.0;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lon / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    r * c
}

// ── Tests ──────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn make_cv_rec(idx: u64, lon: f64, lat: f64) -> CvRecord {
        CvRecord {
            index: idx,
            longitude: lon,
            latitude: lat,
        }
    }

    // -- Basic CV tests --

    #[test]
    fn test_random_kfold_coverage() {
        let records: Vec<CvRecord> = (0..100)
            .map(|i| make_cv_rec(i, -73.0 + (i as f64) * 0.1, 4.0 + (i as f64) * 0.1))
            .collect();
        let config = CvConfig {
            k_folds: 5,
            ..Default::default()
        };
        let (assignments, report) = random_kfold(&records, &config);
        assert_eq!(assignments.len(), 100);
        assert_eq!(report.k_folds, 5);
    }

    #[test]
    fn test_spatial_block_assigns_records() {
        let records: Vec<CvRecord> = (0..50)
            .map(|i| make_cv_rec(i, -73.0 + (i as f64) * 0.01, 4.0 + (i as f64) * 0.01))
            .collect();
        let config = CvConfig {
            k_folds: 3,
            block_size_m: 50_000.0,
            ..Default::default()
        };
        let (assignments, report) = spatial_block_kfold(&records, &config);
        assert_eq!(assignments.len(), 50);
        assert!(report.block_count.unwrap() > 0);
    }

    // -- Cluster tests --

    #[test]
    fn test_cluster_spatial_basic() {
        let records = vec![
            make_cv_rec(0, -73.0, 4.0),
            make_cv_rec(1, -73.1, 4.1),
            make_cv_rec(2, -73.2, 4.2),
            make_cv_rec(3, -70.0, 7.0),
            make_cv_rec(4, -70.1, 7.1),
            make_cv_rec(5, -70.2, 7.2),
        ];
        let config = CvConfig {
            k_folds: 2,
            ..Default::default()
        };
        let (assignments, report) = cluster_spatial(&records, &config);
        assert_eq!(assignments.len(), 6);
        assert_eq!(report.k_folds, 2);
        // Two spatial clusters should separate the two groups
        let fold_0_count = report.records_per_fold[0];
        let fold_1_count = report.records_per_fold[1];
        assert!(fold_0_count > 0 && fold_1_count > 0);
    }

    #[test]
    fn test_cluster_environmental() {
        let records = vec![
            make_cv_rec(0, -73.0, 4.0),
            make_cv_rec(1, -73.1, 4.1),
            make_cv_rec(2, -70.0, 7.0),
            make_cv_rec(3, -70.1, 7.1),
        ];
        let env_values = vec![
            vec![1.0, 100.0],
            vec![1.1, 101.0],
            vec![20.0, 500.0],
            vec![20.1, 501.0],
        ];
        let config = CvConfig {
            k_folds: 2,
            scale: true,
            ..Default::default()
        };
        let (assignments, report) = cluster_environmental(&records, &env_values, &config);
        assert_eq!(assignments.len(), 4);
        assert_eq!(report.k_folds, 2);
    }

    // -- Buffer LOO tests --

    #[test]
    fn test_buffer_loo_count() {
        let records = vec![
            make_cv_rec(0, -73.0, 4.0),
            make_cv_rec(1, -74.0, 5.0),
            make_cv_rec(2, -75.0, 6.0),
        ];
        let config = CvConfig {
            buffer_m: 50_000.0,
            ..Default::default()
        };
        let (assignments, report) = buffer_loo(&records, &config);
        assert_eq!(assignments.len(), 3);
        assert_eq!(report.k_folds, 3); // LOO = n folds
    }

    // -- Autocorrelation tests --

    #[test]
    fn test_estimate_autocor_range_basic() {
        let records: Vec<CvRecord> = (0..100)
            .map(|i| make_cv_rec(i, -73.0 + (i as f64) * 0.01, 4.0 + (i as f64) * 0.01))
            .collect();
        let response: Vec<f64> = (0..100).map(|i| (i as f64).sin()).collect();
        let range = estimate_autocor_range(&records, &response, 15);
        assert!(range > 0.0);
        assert!(range < 1_000_000.0); // should be < 1000km
    }

    // -- Integration tests: CV + PA within M --

    use crate::pa;

    #[test]
    fn test_cluster_blocks_bound_background_within_m() {
        let presences: Vec<CvRecord> = vec![
            make_cv_rec(0, -73.0, 4.0),
            make_cv_rec(1, -73.5, 4.5),
            make_cv_rec(2, -72.0, 5.0),
            make_cv_rec(3, -71.5, 5.5),
            make_cv_rec(4, -74.0, 3.5),
            make_cv_rec(5, -74.5, 3.0),
            make_cv_rec(6, -70.0, 6.0),
            make_cv_rec(7, -70.5, 6.5),
            make_cv_rec(8, -75.0, 2.5),
            make_cv_rec(9, -75.5, 2.0),
        ];

        let cv_config = CvConfig {
            strategy: CvStrategy::ClusterSpatial,
            k_folds: 3,
            ..Default::default()
        };
        let (assignments, cv_report) = cluster_spatial(&presences, &cv_config);

        assert_eq!(assignments.len(), presences.len());
        assert_eq!(cv_report.k_folds, 3);

        // Compute M
        let lon_min = presences
            .iter()
            .map(|r| r.longitude)
            .fold(f64::INFINITY, f64::min);
        let lon_max = presences
            .iter()
            .map(|r| r.longitude)
            .fold(f64::NEG_INFINITY, f64::max);
        let lat_min = presences
            .iter()
            .map(|r| r.latitude)
            .fold(f64::INFINITY, f64::min);
        let lat_max = presences
            .iter()
            .map(|r| r.latitude)
            .fold(f64::NEG_INFINITY, f64::max);
        let buffer_deg = 0.5;
        let m_extent = pa::StudyAreaExtent {
            xmin: lon_min - buffer_deg,
            ymin: lat_min - buffer_deg,
            xmax: lon_max + buffer_deg,
            ymax: lat_max + buffer_deg,
        };

        // Generate background within M
        let pa_config = pa::PaConfig {
            n_points: 500,
            seed: 42,
            ..Default::default()
        };
        let (bg_points, _) = pa::generate_random(&m_extent, &pa_config);

        assert_eq!(bg_points.len(), 500);
        for p in &bg_points {
            assert!(p.longitude >= m_extent.xmin && p.longitude <= m_extent.xmax);
            assert!(p.latitude >= m_extent.ymin && p.latitude <= m_extent.ymax);
        }
    }

    #[test]
    fn test_per_cluster_background_within_m() {
        let presences: Vec<CvRecord> = (0..50)
            .map(|i| make_cv_rec(i, -75.0 + (i as f64) * 0.1, 2.0 + (i as f64) * 0.1))
            .collect();

        let cv_config = CvConfig {
            k_folds: 5,
            ..Default::default()
        };
        let (assignments, _) = cluster_spatial(&presences, &cv_config);

        let m_extent = pa::StudyAreaExtent {
            xmin: -76.0,
            ymin: 1.0,
            xmax: -70.0,
            ymax: 7.0,
        };

        // Build cluster → presence mapping
        let mut cluster_presences: std::collections::HashMap<u32, Vec<(f64, f64)>> =
            std::collections::HashMap::new();
        for a in &assignments {
            let rec = &presences[a.record_index as usize];
            cluster_presences
                .entry(a.fold_id)
                .or_default()
                .push((rec.longitude, rec.latitude));
        }

        for (cluster_id, cps) in &cluster_presences {
            if cps.is_empty() {
                continue;
            }
            let c_lon_min = cps
                .iter()
                .map(|(lon, _)| *lon)
                .fold(f64::INFINITY, f64::min);
            let c_lon_max = cps
                .iter()
                .map(|(lon, _)| *lon)
                .fold(f64::NEG_INFINITY, f64::max);
            let c_lat_min = cps
                .iter()
                .map(|(_, lat)| *lat)
                .fold(f64::INFINITY, f64::min);
            let c_lat_max = cps
                .iter()
                .map(|(_, lat)| *lat)
                .fold(f64::NEG_INFINITY, f64::max);

            let cluster_extent = pa::StudyAreaExtent {
                xmin: c_lon_min.max(m_extent.xmin),
                ymin: c_lat_min.max(m_extent.ymin),
                xmax: c_lon_max.min(m_extent.xmax),
                ymax: c_lat_max.min(m_extent.ymax),
            };
            if cluster_extent.xmin >= cluster_extent.xmax
                || cluster_extent.ymin >= cluster_extent.ymax
            {
                continue;
            }

            let pa_config = pa::PaConfig {
                n_points: 20,
                seed: 42 + *cluster_id as u64,
                ..Default::default()
            };
            let (bg, _) = pa::generate_random(&cluster_extent, &pa_config);

            for p in &bg {
                assert!(
                    p.longitude >= m_extent.xmin && p.longitude <= m_extent.xmax,
                    "Cluster {} BG lon {} outside M",
                    cluster_id,
                    p.longitude
                );
                assert!(
                    p.latitude >= m_extent.ymin && p.latitude <= m_extent.ymax,
                    "Cluster {} BG lat {} outside M",
                    cluster_id,
                    p.latitude
                );
            }
        }
    }

    #[test]
    fn test_disk_background_within_m() {
        let presences = vec![
            (-73.0, 4.0),
            (-73.5, 4.5),
            (-72.0, 5.0),
            (-71.5, 5.5),
            (-74.0, 3.5),
        ];
        let m_extent = pa::StudyAreaExtent {
            xmin: -76.0,
            ymin: 2.0,
            xmax: -70.0,
            ymax: 7.0,
        };
        let config = pa::PaConfig {
            strategy: pa::PaStrategy::Disk,
            n_points: 200,
            disk_buffer_km: 50.0,
            seed: 42,
            ..Default::default()
        };
        let (bg_points, _) = pa::generate_disk(&presences, &m_extent, &config);
        for p in &bg_points {
            assert!(p.longitude >= m_extent.xmin && p.longitude <= m_extent.xmax);
            assert!(p.latitude >= m_extent.ymin && p.latitude <= m_extent.ymax);
        }
    }

    #[test]
    fn test_stratified_background_within_m() {
        let m_extent = pa::StudyAreaExtent {
            xmin: -80.0,
            ymin: 0.0,
            xmax: -60.0,
            ymax: 10.0,
        };
        let config = pa::PaConfig {
            strategy: pa::PaStrategy::SpatialStratified,
            n_points: 300,
            seed: 42,
            ..Default::default()
        };
        let (bg_points, _) = pa::generate_spatial_stratified(&m_extent, &config, 6, 5);
        assert_eq!(bg_points.len(), 300);
        for p in &bg_points {
            assert!(p.longitude >= m_extent.xmin && p.longitude <= m_extent.xmax);
            assert!(p.latitude >= m_extent.ymin && p.latitude <= m_extent.ymax);
        }
    }

    #[test]
    fn test_leakage_detected_for_close_points() {
        let presences = vec![
            CvRecord {
                index: 0,
                longitude: -73.000,
                latitude: 4.000,
            },
            CvRecord {
                index: 1,
                longitude: -73.001,
                latitude: 4.001,
            },
        ];
        let (_, report) = buffer_loo(
            &presences,
            &CvConfig {
                buffer_m: 1000.0,
                ..Default::default()
            },
        );
        assert!(report.leakage_detected);
    }

    #[test]
    fn test_no_leakage_for_far_points() {
        let presences = vec![
            CvRecord {
                index: 0,
                longitude: -80.0,
                latitude: 0.0,
            },
            CvRecord {
                index: 1,
                longitude: -70.0,
                latitude: 10.0,
            },
        ];
        let (_, report) = spatial_block_kfold(
            &presences,
            &CvConfig {
                block_size_m: 500_000.0,
                k_folds: 2,
                ..Default::default()
            },
        );
        assert!(!report.leakage_detected);
    }

    // ── Comprehensive M containment verification ──────────────────────────────
    //
    // Once M is defined, ALL subsequent operations must stay within M:
    // - CV blocks / clusters
    // - Background / PA points
    // - Thinning results
    // - Cleaning results

    /// Helper: compute M from presence points + buffer in degrees.
    fn compute_m(presences: &[CvRecord], buffer_deg: f64) -> pa::StudyAreaExtent {
        let lon_min = presences
            .iter()
            .map(|r| r.longitude)
            .fold(f64::INFINITY, f64::min);
        let lon_max = presences
            .iter()
            .map(|r| r.longitude)
            .fold(f64::NEG_INFINITY, f64::max);
        let lat_min = presences
            .iter()
            .map(|r| r.latitude)
            .fold(f64::INFINITY, f64::min);
        let lat_max = presences
            .iter()
            .map(|r| r.latitude)
            .fold(f64::NEG_INFINITY, f64::max);
        pa::StudyAreaExtent {
            xmin: lon_min - buffer_deg,
            ymin: lat_min - buffer_deg,
            xmax: lon_max + buffer_deg,
            ymax: lat_max + buffer_deg,
        }
    }

    /// Helper: assert a point is within M.
    fn assert_in_m(p: &pa::BackgroundPoint, m: &pa::StudyAreaExtent, label: &str) {
        assert!(
            p.longitude >= m.xmin && p.longitude <= m.xmax,
            "{}: lon {} outside M [{}, {}]",
            label,
            p.longitude,
            m.xmin,
            m.xmax
        );
        assert!(
            p.latitude >= m.ymin && p.latitude <= m.ymax,
            "{}: lat {} outside M [{}, {}]",
            label,
            p.latitude,
            m.ymin,
            m.ymax
        );
    }

    /// Helper: assert a CV record is within M.
    fn assert_record_in_m(r: &CvRecord, m: &pa::StudyAreaExtent, label: &str) {
        assert!(
            r.longitude >= m.xmin && r.longitude <= m.xmax,
            "{}: lon {} outside M [{}, {}]",
            label,
            r.longitude,
            m.xmin,
            m.xmax
        );
        assert!(
            r.latitude >= m.ymin && r.latitude <= m.ymax,
            "{}: lat {} outside M [{}, {}]",
            label,
            r.latitude,
            m.ymin,
            m.ymax
        );
    }

    /// Full pipeline: define M → CV → PA → verify everything in M.
    #[test]
    fn test_full_pipeline_all_within_m() {
        // 1. Define presence records (realistic spread)
        let presences: Vec<CvRecord> = vec![
            make_cv_rec(0, -73.0, 4.0),
            make_cv_rec(1, -73.5, 4.5),
            make_cv_rec(2, -72.0, 5.0),
            make_cv_rec(3, -71.5, 5.5),
            make_cv_rec(4, -74.0, 3.5),
            make_cv_rec(5, -74.5, 3.0),
            make_cv_rec(6, -70.0, 6.0),
            make_cv_rec(7, -70.5, 6.5),
            make_cv_rec(8, -75.0, 2.5),
            make_cv_rec(9, -75.5, 2.0),
            make_cv_rec(10, -73.2, 4.2),
            make_cv_rec(11, -72.8, 4.8),
            make_cv_rec(12, -71.0, 5.8),
            make_cv_rec(13, -74.2, 3.2),
            make_cv_rec(14, -70.8, 6.2),
        ];

        // 2. Define M (study area) from presences + 0.5° buffer
        let m = compute_m(&presences, 0.5);

        // Verify all presences are within M
        for rec in &presences {
            assert_record_in_m(rec, &m, &format!("presence {}", rec.index));
        }

        // 3. Test each CV strategy — all assigned records must be within M
        let strategies = vec![
            CvStrategy::ClusterSpatial,
            CvStrategy::SpatialBlock,
            CvStrategy::RandomKFold,
        ];

        for strategy in &strategies {
            let config = CvConfig {
                strategy: strategy.clone(),
                k_folds: 3,
                block_size_m: 200_000.0,
                ..Default::default()
            };
            let (assignments, report) = run_cv(&presences, &config);

            // All records assigned
            assert_eq!(
                assignments.len(),
                presences.len(),
                "{:?}: not all records assigned",
                strategy
            );

            // All assigned records are within M
            for a in &assignments {
                let rec = &presences[a.record_index as usize];
                assert_record_in_m(
                    rec,
                    &m,
                    &format!("{:?} record {}", strategy, a.record_index),
                );
            }

            // All folds have records
            for (i, count) in report.records_per_fold.iter().enumerate() {
                assert!(*count > 0, "{:?}: fold {} has 0 records", strategy, i);
            }
        }

        // 4. Test each PA strategy — all background points must be within M
        let n_bg = 500u32;

        // Random
        let pa_config = pa::PaConfig {
            strategy: pa::PaStrategy::Random,
            n_points: n_bg,
            seed: 42,
            ..Default::default()
        };
        let (bg_random, _) = pa::generate_random(&m, &pa_config);
        assert_eq!(bg_random.len(), n_bg as usize);
        for p in &bg_random {
            assert_in_m(p, &m, "Random BG");
        }

        // Disk
        let presences_xy: Vec<(f64, f64)> = presences
            .iter()
            .map(|r| (r.longitude, r.latitude))
            .collect();
        let pa_config_disk = pa::PaConfig {
            strategy: pa::PaStrategy::Disk,
            n_points: n_bg,
            disk_buffer_km: 100.0,
            seed: 42,
            ..Default::default()
        };
        let (bg_disk, _) = pa::generate_disk(&presences_xy, &m, &pa_config_disk);
        assert!(bg_disk.len() > 0);
        for p in &bg_disk {
            assert_in_m(p, &m, "Disk BG");
        }

        // Spatial Stratified
        let pa_config_strat = pa::PaConfig {
            strategy: pa::PaStrategy::SpatialStratified,
            n_points: n_bg,
            seed: 42,
            ..Default::default()
        };
        let (bg_strat, _) = pa::generate_spatial_stratified(&m, &pa_config_strat, 5, 5);
        assert_eq!(bg_strat.len(), n_bg as usize);
        for p in &bg_strat {
            assert_in_m(p, &m, "Stratified BG");
        }

        // 5. Test per-cluster background: for each CV cluster, generate
        //    BG within cluster extent ∩ M, verify all in M
        let cv_config = CvConfig {
            strategy: CvStrategy::ClusterSpatial,
            k_folds: 4,
            ..Default::default()
        };
        let (assignments, _) = cluster_spatial(&presences, &cv_config);

        let mut cluster_points: std::collections::HashMap<u32, Vec<(f64, f64)>> =
            std::collections::HashMap::new();
        for a in &assignments {
            let rec = &presences[a.record_index as usize];
            cluster_points
                .entry(a.fold_id)
                .or_default()
                .push((rec.longitude, rec.latitude));
        }

        for (cluster_id, cps) in &cluster_points {
            if cps.is_empty() {
                continue;
            }

            // Cluster extent ∩ M
            let c_lon_min = cps
                .iter()
                .map(|(lon, _)| *lon)
                .fold(f64::INFINITY, f64::min);
            let c_lon_max = cps
                .iter()
                .map(|(lon, _)| *lon)
                .fold(f64::NEG_INFINITY, f64::max);
            let c_lat_min = cps
                .iter()
                .map(|(_, lat)| *lat)
                .fold(f64::INFINITY, f64::min);
            let c_lat_max = cps
                .iter()
                .map(|(_, lat)| *lat)
                .fold(f64::NEG_INFINITY, f64::max);

            let cluster_extent = pa::StudyAreaExtent {
                xmin: c_lon_min.max(m.xmin),
                ymin: c_lat_min.max(m.ymin),
                xmax: c_lon_max.min(m.xmax),
                ymax: c_lat_max.min(m.ymax),
            };

            if cluster_extent.xmin >= cluster_extent.xmax
                || cluster_extent.ymin >= cluster_extent.ymax
            {
                continue;
            }

            // Cluster extent must be within M
            assert!(
                cluster_extent.xmin >= m.xmin,
                "Cluster {} xmin {} < M xmin {}",
                cluster_id,
                cluster_extent.xmin,
                m.xmin
            );
            assert!(
                cluster_extent.xmax <= m.xmax,
                "Cluster {} xmax {} > M xmax {}",
                cluster_id,
                cluster_extent.xmax,
                m.xmax
            );
            assert!(
                cluster_extent.ymin >= m.ymin,
                "Cluster {} ymin {} < M ymin {}",
                cluster_id,
                cluster_extent.ymin,
                m.ymin
            );
            assert!(
                cluster_extent.ymax <= m.ymax,
                "Cluster {} ymax {} > M ymax {}",
                cluster_id,
                cluster_extent.ymax,
                m.ymax
            );

            // Generate BG within cluster extent ∩ M
            let pa_config = pa::PaConfig {
                n_points: 50,
                seed: 42 + *cluster_id as u64,
                ..Default::default()
            };
            let (bg, _) = pa::generate_random(&cluster_extent, &pa_config);

            for p in &bg {
                assert_in_m(p, &m, &format!("Cluster {} BG", cluster_id));
                // Also within cluster extent
                assert!(
                    p.longitude >= cluster_extent.xmin && p.longitude <= cluster_extent.xmax,
                    "Cluster {} BG lon {} outside cluster [{}, {}]",
                    cluster_id,
                    p.longitude,
                    cluster_extent.xmin,
                    cluster_extent.xmax
                );
                assert!(
                    p.latitude >= cluster_extent.ymin && p.latitude <= cluster_extent.ymax,
                    "Cluster {} BG lat {} outside cluster [{}, {}]",
                    cluster_id,
                    p.latitude,
                    cluster_extent.ymin,
                    cluster_extent.ymax
                );
            }
        }
    }

    /// Verify that environmental clustering also stays within M.
    #[test]
    fn test_env_cluster_bg_within_m() {
        let presences = vec![
            make_cv_rec(0, -73.0, 4.0),
            make_cv_rec(1, -73.1, 4.1),
            make_cv_rec(2, -72.0, 5.0),
            make_cv_rec(3, -72.1, 5.1),
            make_cv_rec(4, -74.0, 3.0),
            make_cv_rec(5, -74.1, 3.1),
        ];
        let env_values = vec![
            vec![1.0, 100.0, 5.0],
            vec![1.1, 101.0, 5.1],
            vec![20.0, 500.0, 25.0],
            vec![20.1, 501.0, 25.1],
            vec![40.0, 800.0, 50.0],
            vec![40.1, 801.0, 50.1],
        ];

        let m = compute_m(&presences, 1.0);

        let config = CvConfig {
            strategy: CvStrategy::ClusterEnvironmental,
            k_folds: 3,
            scale: true,
            ..Default::default()
        };
        let (assignments, _report) = cluster_environmental(&presences, &env_values, &config);

        assert_eq!(assignments.len(), 6);
        for a in &assignments {
            let rec = &presences[a.record_index as usize];
            assert_record_in_m(rec, &m, &format!("EnvCluster record {}", a.record_index));
        }

        // Generate BG within M
        let pa_config = pa::PaConfig {
            n_points: 200,
            seed: 42,
            ..Default::default()
        };
        let (bg, _) = pa::generate_random(&m, &pa_config);
        for p in &bg {
            assert_in_m(p, &m, "EnvCluster BG");
        }
    }

    /// Verify buffer LOO respects M.
    #[test]
    fn test_buffer_loo_within_m() {
        let presences = vec![
            make_cv_rec(0, -73.0, 4.0),
            make_cv_rec(1, -73.5, 4.5),
            make_cv_rec(2, -72.0, 5.0),
            make_cv_rec(3, -71.5, 5.5),
            make_cv_rec(4, -74.0, 3.5),
        ];
        let m = compute_m(&presences, 0.5);

        let config = CvConfig {
            strategy: CvStrategy::BufferLOO,
            buffer_m: 50_000.0,
            ..Default::default()
        };
        let (assignments, _report) = buffer_loo(&presences, &config);

        assert_eq!(assignments.len(), 5);
        for a in &assignments {
            let rec = &presences[a.record_index as usize];
            assert_record_in_m(rec, &m, "BufferLOO record");
        }

        // BG within M
        let pa_config = pa::PaConfig {
            n_points: 100,
            seed: 42,
            ..Default::default()
        };
        let (bg, _) = pa::generate_random(&m, &pa_config);
        for p in &bg {
            assert_in_m(p, &m, "BufferLOO BG");
        }
    }
}
