//! Projection engine: project trained models to any climate × any region.
//!
//! Supports 4 projection scenarios:
//! 1. Same climate, different region (e.g., current → China/Asia)
//! 2. Same climate, global (current → global)
//! 3. Future climate (current model → SSP/RCP scenarios)
//! 4. Paleoclimate (current model → LGM/mid-Holocene etc.)
//!
//! The model is trained on environmental variables from M region.
//! Projection applies the model to raster data from the target climate/region.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// Projection scenario type.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProjectionScenario {
    /// Project to same climate, different region.
    SameClimateRegion,
    /// Project to same climate, global extent.
    SameClimateGlobal,
    /// Project to future climate scenario.
    FutureClimate,
    /// Project to paleoclimate.
    Paleoclimate,
}

/// Target region definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetRegion {
    pub name: String,
    pub extent: Extent,
    pub source: RegionSource,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Extent {
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RegionSource {
    /// Auto-detect from raster extent.
    Auto,
    /// User-specified extent.
    Manual,
    /// From shapefile.
    Shapefile,
    /// Predefined region (China, Asia, etc.).
    Predefined,
}

/// Climate data source for projection.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClimateSource {
    pub name: String,
    pub climate_type: ClimateType,
    pub time_period: Option<String>,
    pub scenario: Option<String>,
    pub raster_dir: String,
    pub variable_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ClimateType {
    Current,
    Future,
    Paleoclimate,
}

/// Full projection specification.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionSpec {
    pub scenario: ProjectionScenario,
    pub target_region: TargetRegion,
    pub climate_source: ClimateSource,
    pub output_path: String,
    pub binary: bool,
    pub threshold: f64,
    pub clamp: bool,       // clamp values outside training range
    pub mess: bool,        // compute MESS
    pub exdet: bool,       // compute ExDet
    pub uncertainty: bool, // compute ensemble uncertainty
}

/// Projection result.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionResult {
    pub spec: ProjectionSpec,
    pub output_path: String,
    pub raster_width: usize,
    pub raster_height: usize,
    pub suitable_area_km2: Option<f64>,
    pub mean_probability: f64,
    pub mess_path: Option<String>,
    pub exdet_path: Option<String>,
    pub uncertainty_path: Option<String>,
    pub clamp_count: Option<usize>,
}

/// Predefined regions for quick selection.
pub fn predefined_regions() -> Vec<TargetRegion> {
    vec![
        TargetRegion {
            name: "Global".to_string(),
            extent: Extent {
                xmin: -180.0,
                ymin: -90.0,
                xmax: 180.0,
                ymax: 90.0,
            },
            source: RegionSource::Predefined,
        },
        TargetRegion {
            name: "China".to_string(),
            extent: Extent {
                xmin: 73.0,
                ymin: 18.0,
                xmax: 135.0,
                ymax: 54.0,
            },
            source: RegionSource::Predefined,
        },
        TargetRegion {
            name: "Asia".to_string(),
            extent: Extent {
                xmin: 26.0,
                ymin: -10.0,
                xmax: 180.0,
                ymax: 80.0,
            },
            source: RegionSource::Predefined,
        },
        TargetRegion {
            name: "Europe".to_string(),
            extent: Extent {
                xmin: -25.0,
                ymin: 35.0,
                xmax: 45.0,
                ymax: 72.0,
            },
            source: RegionSource::Predefined,
        },
        TargetRegion {
            name: "Africa".to_string(),
            extent: Extent {
                xmin: -20.0,
                ymin: -35.0,
                xmax: 55.0,
                ymax: 38.0,
            },
            source: RegionSource::Predefined,
        },
        TargetRegion {
            name: "North America".to_string(),
            extent: Extent {
                xmin: -170.0,
                ymin: 15.0,
                xmax: -50.0,
                ymax: 75.0,
            },
            source: RegionSource::Predefined,
        },
        TargetRegion {
            name: "South America".to_string(),
            extent: Extent {
                xmin: -82.0,
                ymin: -56.0,
                xmax: -34.0,
                ymax: 13.0,
            },
            source: RegionSource::Predefined,
        },
        TargetRegion {
            name: "Oceania".to_string(),
            extent: Extent {
                xmin: 110.0,
                ymin: -47.0,
                xmax: 180.0,
                ymax: -10.0,
            },
            source: RegionSource::Predefined,
        },
    ]
}

/// Predefined climate scenarios.
pub fn predefined_climates() -> Vec<ClimateSource> {
    vec![
        ClimateSource {
            name: "WorldClim 2.1 Current".to_string(),
            climate_type: ClimateType::Current,
            time_period: Some("1970-2000".to_string()),
            scenario: None,
            raster_dir: "wc2.1_5m_bio".to_string(),
            variable_names: (1..=19).map(|i| format!("bio{}", i)).collect(),
        },
        ClimateSource {
            name: "WorldClim 2.1 SSP126 2041-2060".to_string(),
            climate_type: ClimateType::Future,
            time_period: Some("2041-2060".to_string()),
            scenario: Some("SSP126".to_string()),
            raster_dir: "wc2.1_5m_bioc_ACCESS-CM2_ssp126_2041-2060.tif".to_string(),
            variable_names: (1..=19).map(|i| format!("bio{}", i)).collect(),
        },
        ClimateSource {
            name: "WorldClim 2.1 SSP245 2041-2060".to_string(),
            climate_type: ClimateType::Future,
            time_period: Some("2041-2060".to_string()),
            scenario: Some("SSP245".to_string()),
            raster_dir: "wc2.1_5m_bioc_ACCESS-CM2_ssp245_2041-2060.tif".to_string(),
            variable_names: (1..=19).map(|i| format!("bio{}", i)).collect(),
        },
        ClimateSource {
            name: "WorldClim 2.1 SSP585 2041-2060".to_string(),
            climate_type: ClimateType::Future,
            time_period: Some("2041-2060".to_string()),
            scenario: Some("SSP585".to_string()),
            raster_dir: "wc2.1_5m_bioc_ACCESS-CM2_ssp585_2041-2060.tif".to_string(),
            variable_names: (1..=19).map(|i| format!("bio{}", i)).collect(),
        },
    ]
}

/// Compute suitable area in km² from a probability raster.
pub fn compute_suitable_area(probability: &[f64], threshold: f64, pixel_area_km2: f64) -> f64 {
    probability.iter().filter(|&&p| p >= threshold).count() as f64 * pixel_area_km2
}

/// Compute centroid of suitable area.
pub fn compute_centroid(
    probability: &[f64],
    threshold: f64,
    width: usize,
    height: usize,
    extent: &Extent,
) -> Option<(f64, f64)> {
    let res_x = (extent.xmax - extent.xmin) / width as f64;
    let res_y = (extent.ymax - extent.ymin) / height as f64;

    let mut sum_lon = 0.0f64;
    let mut sum_lat = 0.0f64;
    let mut count = 0.0f64;

    for row in 0..height {
        for col in 0..width {
            let idx = row * width + col;
            if idx < probability.len() && probability[idx] >= threshold {
                let lon = extent.xmin + (col as f64 + 0.5) * res_x;
                let lat = extent.ymax - (row as f64 + 0.5) * res_y;
                sum_lon += lon;
                sum_lat += lat;
                count += 1.0;
            }
        }
    }

    if count > 0.0 {
        Some((sum_lon / count, sum_lat / count))
    } else {
        None
    }
}

/// Compute centroid shift between two projections (in km).
pub fn compute_centroid_shift_km(centroid1: (f64, f64), centroid2: (f64, f64)) -> f64 {
    haversine_km(centroid1.0, centroid1.1, centroid2.0, centroid2.1)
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

/// Generate projection report comparing current and future scenarios.
pub fn compare_projections(
    current: &ProjectionResult,
    future: &ProjectionResult,
) -> ProjectionComparison {
    let area_change_pct = if let (Some(curr_area), Some(fut_area)) =
        (current.suitable_area_km2, future.suitable_area_km2)
    {
        if curr_area > 0.0 {
            ((fut_area - curr_area) / curr_area) * 100.0
        } else {
            0.0
        }
    } else {
        0.0
    };

    let centroid_shift_km = 0.0; // Would need actual centroids from raster data

    ProjectionComparison {
        current_scenario: current.spec.climate_source.name.clone(),
        future_scenario: future.spec.climate_source.name.clone(),
        current_area_km2: current.suitable_area_km2,
        future_area_km2: future.suitable_area_km2,
        area_change_pct,
        centroid_shift_km,
    }
}

/// Projection comparison result.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionComparison {
    pub current_scenario: String,
    pub future_scenario: String,
    pub current_area_km2: Option<f64>,
    pub future_area_km2: Option<f64>,
    pub area_change_pct: f64,
    pub centroid_shift_km: f64,
}

/// Interactive projection configuration.
pub fn prompt_projection_config() -> Vec<ProjectionSpec> {
    use std::io::{self, Write as _};

    let mut specs = Vec::new();

    println!("\n=== Projection Configuration ===\n");

    // Select scenario type
    println!("Projection scenarios:");
    println!("  1. Current climate → different region (e.g., China, Asia)");
    println!("  2. Current climate → global");
    println!("  3. Future climate → region or global");
    println!("  4. Paleoclimate → region or global");
    println!("  5. Multiple scenarios (batch)");
    print!("Select [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();

    match input.trim() {
        "5" => {
            // Batch mode: select multiple
            println!("\nSelect target regions (comma-separated numbers):");
            let regions = predefined_regions();
            for (i, r) in regions.iter().enumerate() {
                println!("  {}. {}", i + 1, r.name);
            }
            print!("Regions [1]: ");
            io::stdout().flush().ok();
            let mut input = String::new();
            io::stdin().read_line(&mut input).ok();
            let region_indices: Vec<usize> = input
                .trim()
                .split(',')
                .filter_map(|s| s.trim().parse::<usize>().ok())
                .map(|i| i - 1)
                .collect();

            println!("\nSelect climate scenarios (comma-separated numbers):");
            let climates = predefined_climates();
            for (i, c) in climates.iter().enumerate() {
                println!("  {}. {}", i + 1, c.name);
            }
            print!("Climates [1]: ");
            io::stdout().flush().ok();
            let mut input = String::new();
            io::stdin().read_line(&mut input).ok();
            let climate_indices: Vec<usize> = input
                .trim()
                .split(',')
                .filter_map(|s| s.trim().parse::<usize>().ok())
                .map(|i| i - 1)
                .collect();

            for &ri in &region_indices {
                for &ci in &climate_indices {
                    if ri < regions.len() && ci < climates.len() {
                        let scenario = match climates[ci].climate_type {
                            ClimateType::Current => ProjectionScenario::SameClimateRegion,
                            ClimateType::Future => ProjectionScenario::FutureClimate,
                            ClimateType::Paleoclimate => ProjectionScenario::Paleoclimate,
                        };
                        specs.push(ProjectionSpec {
                            scenario,
                            target_region: regions[ri].clone(),
                            climate_source: climates[ci].clone(),
                            output_path: format!(
                                "projection_{}_{}.tif",
                                regions[ri].name, climates[ci].name
                            ),
                            binary: true,
                            threshold: 0.5,
                            clamp: true,
                            mess: true,
                            exdet: false,
                            uncertainty: false,
                        });
                    }
                }
            }
        }
        _ => {
            // Single scenario
            let scenario = match input.trim() {
                "2" => ProjectionScenario::SameClimateGlobal,
                "3" => ProjectionScenario::FutureClimate,
                "4" => ProjectionScenario::Paleoclimate,
                _ => ProjectionScenario::SameClimateRegion,
            };

            // Select region
            println!("\nTarget regions:");
            let regions = predefined_regions();
            for (i, r) in regions.iter().enumerate() {
                println!("  {}. {}", i + 1, r.name);
            }
            print!("Select region [1]: ");
            io::stdout().flush().ok();
            let mut input = String::new();
            io::stdin().read_line(&mut input).ok();
            let region_idx: usize = input.trim().parse::<usize>().unwrap_or(1).saturating_sub(1);
            let region = regions
                .get(region_idx)
                .cloned()
                .unwrap_or_else(|| regions[0].clone());

            // Select climate
            println!("\nClimate scenarios:");
            let climates = predefined_climates();
            for (i, c) in climates.iter().enumerate() {
                println!("  {}. {}", i + 1, c.name);
            }
            print!("Select climate [1]: ");
            io::stdout().flush().ok();
            let mut input = String::new();
            io::stdin().read_line(&mut input).ok();
            let climate_idx: usize = input.trim().parse::<usize>().unwrap_or(1).saturating_sub(1);
            let climate = climates
                .get(climate_idx)
                .cloned()
                .unwrap_or_else(|| climates[0].clone());

            // MESS/ExDet
            print!("Compute MESS? [Y/n]: ");
            io::stdout().flush().ok();
            let mut input = String::new();
            io::stdin().read_line(&mut input).ok();
            let mess = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

            print!("Compute ExDet? [Y/n]: ");
            io::stdout().flush().ok();
            let mut input = String::new();
            io::stdin().read_line(&mut input).ok();
            let exdet = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

            // Clamp
            print!("Clamp values outside training range? [Y/n]: ");
            io::stdout().flush().ok();
            let mut input = String::new();
            io::stdin().read_line(&mut input).ok();
            let clamp = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

            let output_name = format!(
                "projection_{}_{}",
                region.name.replace(" ", "_"),
                climate.name.replace(" ", "_")
            );

            specs.push(ProjectionSpec {
                scenario,
                target_region: region,
                climate_source: climate,
                output_path: format!("{}.tif", output_name),
                binary: true,
                threshold: 0.5,
                clamp,
                mess,
                exdet,
                uncertainty: false,
            });
        }
    }

    specs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_predefined_regions() {
        let regions = predefined_regions();
        assert!(regions.len() >= 7);
        assert_eq!(regions[0].name, "Global");
        assert_eq!(regions[1].name, "China");
    }

    #[test]
    fn test_predefined_climates() {
        let climates = predefined_climates();
        assert!(climates.len() >= 4);
        assert_eq!(climates[0].climate_type, ClimateType::Current);
        assert_eq!(climates[1].climate_type, ClimateType::Future);
    }

    #[test]
    fn test_compute_suitable_area() {
        let prob = vec![0.8, 0.3, 0.6, 0.1, 0.9];
        let area = compute_suitable_area(&prob, 0.5, 100.0);
        assert_eq!(area, 300.0); // 3 pixels * 100 km²
    }

    #[test]
    fn test_compute_centroid() {
        // 4x4 grid, threshold 0.5
        let prob = vec![
            0.1, 0.2, 0.8, 0.9, 0.3, 0.7, 0.6, 0.4, 0.2, 0.5, 0.3, 0.1, 0.1, 0.2, 0.1, 0.1,
        ];
        let extent = Extent {
            xmin: 0.0,
            ymin: 0.0,
            xmax: 4.0,
            ymax: 4.0,
        };
        let centroid = compute_centroid(&prob, 0.5, 4, 4, &extent);
        assert!(centroid.is_some());
        let (lon, lat) = centroid.unwrap();
        assert!(lon > 0.0 && lon < 4.0);
        assert!(lat > 0.0 && lat < 4.0);
    }

    #[test]
    fn test_centroid_shift() {
        let c1 = (100.0, 30.0);
        let c2 = (101.0, 31.0);
        let shift = compute_centroid_shift_km(c1, c2);
        assert!(shift > 100.0 && shift < 200.0); // ~140 km
    }

    #[test]
    fn test_haversine() {
        let d = haversine_km(-74.0, 40.7, -118.2, 34.0);
        assert!((d - 3944.0).abs() < 50.0);
    }

    #[test]
    fn test_scenario_serialization() {
        let spec = ProjectionSpec {
            scenario: ProjectionScenario::FutureClimate,
            target_region: predefined_regions()[1].clone(),
            climate_source: predefined_climates()[1].clone(),
            output_path: "test.tif".to_string(),
            binary: true,
            threshold: 0.5,
            clamp: true,
            mess: true,
            exdet: false,
            uncertainty: false,
        };
        let json = serde_json::to_string(&spec).unwrap();
        assert!(json.contains("FUTURE_CLIMATE"));
        assert!(json.contains("China"));
    }

    #[test]
    fn test_compare_projections() {
        let current = ProjectionResult {
            spec: ProjectionSpec {
                scenario: ProjectionScenario::SameClimateGlobal,
                target_region: predefined_regions()[0].clone(),
                climate_source: predefined_climates()[0].clone(),
                output_path: "current.tif".to_string(),
                binary: true,
                threshold: 0.5,
                clamp: true,
                mess: false,
                exdet: false,
                uncertainty: false,
            },
            output_path: "current.tif".to_string(),
            raster_width: 4320,
            raster_height: 2160,
            suitable_area_km2: Some(1000000.0),
            mean_probability: 0.45,
            mess_path: None,
            exdet_path: None,
            uncertainty_path: None,
            clamp_count: None,
        };

        let future = ProjectionResult {
            spec: ProjectionSpec {
                scenario: ProjectionScenario::FutureClimate,
                target_region: predefined_regions()[0].clone(),
                climate_source: predefined_climates()[1].clone(),
                output_path: "future.tif".to_string(),
                binary: true,
                threshold: 0.5,
                clamp: true,
                mess: false,
                exdet: false,
                uncertainty: false,
            },
            output_path: "future.tif".to_string(),
            raster_width: 4320,
            raster_height: 2160,
            suitable_area_km2: Some(800000.0),
            mean_probability: 0.38,
            mess_path: None,
            exdet_path: None,
            uncertainty_path: None,
            clamp_count: None,
        };

        let comparison = compare_projections(&current, &future);
        assert!((comparison.area_change_pct - (-20.0)).abs() < 0.1);
    }
}
