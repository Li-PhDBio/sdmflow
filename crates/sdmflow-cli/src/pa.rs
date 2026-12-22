//! Pseudo-absence / background sampling strategies.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// PA sampling strategy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaStrategy {
    /// Random points within study area.
    Random,
    /// Disk-based: random points within buffered distance of presence points.
    Disk,
    /// Surface Range Exclusion: exclude presence-suitable areas.
    Sre,
    /// User-provided background points.
    UserDefined,
    /// KDE-weighted: sample density proportional to kernel density of presences.
    KdeWeighted,
    /// Target-group background: use detection records from co-occurring species.
    TargetGroup,
    /// Spatial-stratified: equal samples per spatial stratum.
    SpatialStratified,
}

/// Configuration for PA sampling.
#[derive(Debug, Clone)]
pub struct PaConfig {
    pub strategy: PaStrategy,
    /// Number of pseudo-absence / background points to generate.
    pub n_points: u32,
    /// Buffer distance in km for disk-based sampling.
    pub disk_buffer_km: f64,
    /// Number of KDE bandwidths to try.
    pub kde_bandwidths: Vec<f64>,
    /// Random seed.
    pub seed: u64,
}

impl Default for PaConfig {
    fn default() -> Self {
        Self {
            strategy: PaStrategy::Random,
            n_points: 10000,
            disk_buffer_km: 100.0,
            kde_bandwidths: vec![0.5, 1.0, 2.0],
            seed: 42,
        }
    }
}

/// A generated background/pseudo-absence point.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackgroundPoint {
    pub index: u64,
    pub longitude: f64,
    pub latitude: f64,
    pub weight: f64,
}

/// Study area extent for background generation.
#[derive(Debug, Clone)]
pub struct StudyAreaExtent {
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

/// Result of PA generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaReport {
    pub strategy: PaStrategy,
    pub requested_count: u32,
    pub generated_count: u32,
    pub study_area_extent: Option<ExtentRecord>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtentRecord {
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

/// Generate random background points within study area.
pub fn generate_random(
    extent: &StudyAreaExtent,
    config: &PaConfig,
) -> (Vec<BackgroundPoint>, PaReport) {
    let mut rng = config.seed.max(1);
    let mut points = Vec::new();

    for i in 0..config.n_points {
        let lon = extent.xmin + xorshift_double(&mut rng) * (extent.xmax - extent.xmin);
        let lat = extent.ymin + xorshift_double(&mut rng) * (extent.ymax - extent.ymin);
        points.push(BackgroundPoint {
            index: i as u64,
            longitude: lon,
            latitude: lat,
            weight: 1.0,
        });
    }

    (
        points,
        PaReport {
            strategy: PaStrategy::Random,
            requested_count: config.n_points,
            generated_count: config.n_points,
            study_area_extent: Some(ExtentRecord {
                xmin: extent.xmin,
                ymin: extent.ymin,
                xmax: extent.xmax,
                ymax: extent.ymax,
            }),
            message: format!(
                "Generated {} random background points in [{}, {}] x [{}, {}]",
                config.n_points, extent.xmin, extent.xmax, extent.ymin, extent.ymax
            ),
        },
    )
}

/// Generate disk-based background points: random within `disk_buffer_km` of presence points.
pub fn generate_disk(
    presences: &[(f64, f64)],
    extent: &StudyAreaExtent,
    config: &PaConfig,
) -> (Vec<BackgroundPoint>, PaReport) {
    let mut rng = config.seed.max(1);
    let mut points = Vec::new();
    let n = config.n_points;
    let buffer_deg = config.disk_buffer_km / 111.0; // rough conversion

    let mut attempts = 0;
    let max_attempts = (n as u64) * 10;

    while (points.len() as u32) < n && attempts < max_attempts {
        // Pick a random presence point
        let p_idx = (xorshift_u64(&mut rng) as usize) % presences.len();
        let (px, py) = presences[p_idx];

        // Generate random offset within buffer
        let dx = (xorshift_double(&mut rng) * 2.0 - 1.0) * buffer_deg;
        let dy = (xorshift_double(&mut rng) * 2.0 - 1.0) * buffer_deg;
        let lon = px + dx;
        let lat = py + dy;

        // Check within extent
        if lon >= extent.xmin && lon <= extent.xmax && lat >= extent.ymin && lat <= extent.ymax {
            points.push(BackgroundPoint {
                index: points.len() as u64,
                longitude: lon,
                latitude: lat,
                weight: 1.0,
            });
        }
        attempts += 1;
    }

    let generated = points.len() as u32;
    (
        points,
        PaReport {
            strategy: PaStrategy::Disk,
            requested_count: n,
            generated_count: generated,
            study_area_extent: Some(ExtentRecord {
                xmin: extent.xmin,
                ymin: extent.ymin,
                xmax: extent.xmax,
                ymax: extent.ymax,
            }),
            message: format!(
                "Generated {} disk-based background points (buffer {} km, {} attempts)",
                generated, config.disk_buffer_km, attempts
            ),
        },
    )
}

/// Generate spatial-stratified background: divide study area into strata,
/// sample equally from each stratum.
pub fn generate_spatial_stratified(
    extent: &StudyAreaExtent,
    config: &PaConfig,
    n_strata_x: u32,
    n_strata_y: u32,
) -> (Vec<BackgroundPoint>, PaReport) {
    let mut rng = config.seed.max(1);
    let mut points = Vec::new();
    let total_strata = n_strata_x * n_strata_y;
    let per_stratum = config.n_points / total_strata;

    let cell_w = (extent.xmax - extent.xmin) / n_strata_x as f64;
    let cell_h = (extent.ymax - extent.ymin) / n_strata_y as f64;

    for sx in 0..n_strata_x {
        for sy in 0..n_strata_y {
            let x0 = extent.xmin + sx as f64 * cell_w;
            let y0 = extent.ymin + sy as f64 * cell_h;

            for _ in 0..per_stratum {
                let lon = x0 + xorshift_double(&mut rng) * cell_w;
                let lat = y0 + xorshift_double(&mut rng) * cell_h;
                points.push(BackgroundPoint {
                    index: points.len() as u64,
                    longitude: lon,
                    latitude: lat,
                    weight: 1.0,
                });
            }
        }
    }

    let generated = points.len() as u32;
    (
        points,
        PaReport {
            strategy: PaStrategy::SpatialStratified,
            requested_count: config.n_points,
            generated_count: generated,
            study_area_extent: Some(ExtentRecord {
                xmin: extent.xmin,
                ymin: extent.ymin,
                xmax: extent.xmax,
                ymax: extent.ymax,
            }),
            message: format!(
                "Generated {} spatial-stratified background points ({}x{} strata, {} per stratum)",
                generated, n_strata_x, n_strata_y, per_stratum
            ),
        },
    )
}

/// xorshift64 PRNG returning u64.
fn xorshift_u64(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// xorshift64 PRNG returning [0.0, 1.0).
fn xorshift_double(state: &mut u64) -> f64 {
    (xorshift_u64(state) >> 11) as f64 / ((1u64 << 53) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_extent() -> StudyAreaExtent {
        StudyAreaExtent {
            xmin: -180.0,
            ymin: -90.0,
            xmax: 180.0,
            ymax: 90.0,
        }
    }

    #[test]
    fn test_random_count() {
        let config = PaConfig {
            n_points: 100,
            ..Default::default()
        };
        let (points, report) = generate_random(&test_extent(), &config);
        assert_eq!(points.len(), 100);
        assert_eq!(report.generated_count, 100);
    }

    #[test]
    fn test_random_within_extent() {
        let extent = StudyAreaExtent {
            xmin: -10.0,
            ymin: -5.0,
            xmax: 10.0,
            ymax: 5.0,
        };
        let config = PaConfig {
            n_points: 1000,
            ..Default::default()
        };
        let (points, _) = generate_random(&extent, &config);
        for p in &points {
            assert!(p.longitude >= -10.0 && p.longitude <= 10.0);
            assert!(p.latitude >= -5.0 && p.latitude <= 5.0);
        }
    }

    #[test]
    fn test_disk_sampling_near_presences() {
        let presences = vec![(0.0, 0.0), (1.0, 1.0)];
        let extent = StudyAreaExtent {
            xmin: -10.0,
            ymin: -10.0,
            xmax: 10.0,
            ymax: 10.0,
        };
        let config = PaConfig {
            n_points: 100,
            disk_buffer_km: 50.0,
            ..Default::default()
        };
        let (points, report) = generate_disk(&presences, &extent, &config);
        assert!(report.generated_count > 0);
        // All points should be within ~50km (≈0.45°) of a presence
        for p in &points {
            let near = presences.iter().any(|(px, py)| {
                let d = ((p.longitude - px).powi(2) + (p.latitude - py).powi(2)).sqrt();
                d < 1.0 // generous tolerance
            });
            assert!(
                near,
                "Point ({}, {}) not near any presence",
                p.longitude, p.latitude
            );
        }
    }

    #[test]
    fn test_spatial_stratified_even_distribution() {
        let config = PaConfig {
            n_points: 100,
            ..Default::default()
        };
        let (points, report) = generate_spatial_stratified(&test_extent(), &config, 5, 5);
        assert_eq!(points.len(), 100);
        assert_eq!(report.generated_count, 100);
    }

    #[test]
    fn test_deterministic_output() {
        let config1 = PaConfig {
            n_points: 50,
            seed: 42,
            ..Default::default()
        };
        let config2 = PaConfig {
            n_points: 50,
            seed: 42,
            ..Default::default()
        };
        let (p1, _) = generate_random(&test_extent(), &config1);
        let (p2, _) = generate_random(&test_extent(), &config2);
        for (a, b) in p1.iter().zip(p2.iter()) {
            assert!((a.longitude - b.longitude).abs() < 1e-10);
            assert!((a.latitude - b.latitude).abs() < 1e-10);
        }
    }
}
