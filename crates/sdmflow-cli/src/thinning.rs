/// Spatial thinning: reduce spatial clustering of occurrence records.
use serde::{Deserialize, Serialize};

/// Thinning strategy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ThinningStrategy {
    /// Remove records within `distance_km` of an already-selected record.
    DistanceBased,
    /// Keep one record per grid cell of `cell_size_deg` degrees.
    GridCell,
}

/// Configuration for thinning.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ThinningConfig {
    pub strategy: ThinningStrategy,
    /// Distance threshold in kilometers (for distance-based thinning).
    pub distance_km: f64,
    /// Grid cell size in degrees (for grid-cell thinning).
    pub cell_size_deg: f64,
    /// Random seed for reproducibility.
    pub seed: u64,
}

impl Default for ThinningConfig {
    fn default() -> Self {
        Self {
            strategy: ThinningStrategy::DistanceBased,
            distance_km: 10.0,
            cell_size_deg: 0.5,
            seed: 42,
        }
    }
}

/// Result of thinning.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinningReport {
    pub input_count: u64,
    pub output_count: u64,
    pub removed_count: u64,
    pub strategy: ThinningStrategy,
    pub distance_km: Option<f64>,
    pub cell_size_deg: Option<f64>,
}

/// An occurrence record for thinning (minimal fields).
#[derive(Debug, Clone)]
pub struct ThinRecord {
    #[allow(dead_code)]
    pub row_index: u64,
    pub longitude: f64,
    pub latitude: f64,
}

/// Apply distance-based thinning. Greedy algorithm: iterate records in order,
/// keep a record if no previously-kept record is within `distance_km`.
pub fn thin_distance(records: &[ThinRecord], distance_km: f64) -> (Vec<usize>, ThinningReport) {
    let mut kept: Vec<usize> = Vec::new();
    let mut kept_coords: Vec<(f64, f64)> = Vec::new();

    for (i, rec) in records.iter().enumerate() {
        let too_close = kept_coords.iter().any(|(lon, lat)| {
            haversine_km(rec.longitude, rec.latitude, *lon, *lat) < distance_km
        });

        if !too_close {
            kept.push(i);
            kept_coords.push((rec.longitude, rec.latitude));
        }
    }

    (
        kept.clone(),
        ThinningReport {
            input_count: records.len() as u64,
            output_count: kept.len() as u64,
            removed_count: (records.len() - kept.len()) as u64,
            strategy: ThinningStrategy::DistanceBased,
            distance_km: Some(distance_km),
            cell_size_deg: None,
        },
    )
}

/// Apply grid-cell thinning. Assign each record to a grid cell, keep one per cell.
pub fn thin_grid_cell(records: &[ThinRecord], cell_size_deg: f64) -> (Vec<usize>, ThinningReport) {
    use std::collections::HashMap;

    let mut cells: HashMap<(i64, i64), usize> = HashMap::new();

    for (i, rec) in records.iter().enumerate() {
        let cell_x = (rec.longitude / cell_size_deg).floor() as i64;
        let cell_y = (rec.latitude / cell_size_deg).floor() as i64;
        cells.entry((cell_x, cell_y)).or_insert(i);
    }

    let mut kept: Vec<usize> = cells.values().copied().collect();
    kept.sort_unstable();

    (
        kept.clone(),
        ThinningReport {
            input_count: records.len() as u64,
            output_count: kept.len() as u64,
            removed_count: (records.len() - kept.len()) as u64,
            strategy: ThinningStrategy::GridCell,
            distance_km: None,
            cell_size_deg: Some(cell_size_deg),
        },
    )
}

/// Haversine distance in kilometers between two points.
fn haversine_km(lon1: f64, lat1: f64, lon2: f64, lat2: f64) -> f64 {
    let r = 6371.0; // Earth radius in km
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lon / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    r * c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_thin(idx: u64, lon: f64, lat: f64) -> ThinRecord {
        ThinRecord {
            row_index: idx,
            longitude: lon,
            latitude: lat,
        }
    }

    #[test]
    fn test_haversine_same_point() {
        let d = haversine_km(-73.0, 4.5, -73.0, 4.5);
        assert!(d < 0.001);
    }

    #[test]
    fn test_haversine_known_distance() {
        // New York to Los Angeles ~ 3944 km
        let d = haversine_km(-74.0, 40.7, -118.2, 34.0);
        assert!((d - 3944.0).abs() < 50.0);
    }

    #[test]
    fn test_distance_thinning_removes_close() {
        let records = vec![
            make_thin(0, -73.0, 4.5),
            make_thin(1, -73.001, 4.501), // ~130m away
            make_thin(2, -74.0, 5.0),     // ~130km away
        ];
        let (kept, report) = thin_distance(&records, 10.0);
        assert_eq!(report.input_count, 3);
        assert_eq!(report.output_count, 2);
        assert_eq!(report.removed_count, 1);
        assert!(kept.contains(&0));
        assert!(kept.contains(&2));
    }

    #[test]
    fn test_distance_thinning_all_far() {
        let records = vec![
            make_thin(0, -73.0, 4.5),
            make_thin(1, -74.0, 5.0),
            make_thin(2, -75.0, 6.0),
        ];
        let (kept, report) = thin_distance(&records, 10.0);
        assert_eq!(report.output_count, 3);
    }

    #[test]
    fn test_grid_cell_thinning() {
        let records = vec![
            make_thin(0, 73.0, 4.5),
            make_thin(1, 73.01, 4.51), // same 0.5° cell
            make_thin(2, 74.0, 5.0),   // different cell
        ];
        let (kept, report) = thin_grid_cell(&records, 0.5);
        assert_eq!(report.output_count, 2);
    }

    #[test]
    fn test_grid_cell_preserves_first() {
        let records = vec![
            make_thin(0, 73.0, 4.5),
            make_thin(1, 73.01, 4.51),
        ];
        let (kept, _) = thin_grid_cell(&records, 0.5);
        assert_eq!(kept, vec![0]); // first record in cell is kept
    }
}
