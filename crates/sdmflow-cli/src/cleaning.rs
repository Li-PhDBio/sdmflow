/// Occurrence cleaning: coordinate validation, duplicate detection, review queue.
use serde::{Deserialize, Serialize};

/// An occurrence record for cleaning.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OccurrenceRecord {
    pub row_index: u64,
    pub species: String,
    pub longitude: f64,
    pub latitude: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<serde_json::Value>,
}

/// Cleaning issue found during validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleaningIssue {
    pub row_index: u64,
    pub code: String,
    pub severity: IssueSeverity,
    pub message: String,
    pub suggested_fix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IssueSeverity {
    Error,
    Warning,
    Info,
}

/// Result of cleaning an occurrence table.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleaningReport {
    pub total_records: u64,
    pub valid_records: u64,
    pub flagged_records: u64,
    pub removed_records: u64,
    pub issues: Vec<CleaningIssue>,
    pub duplicates_removed: u64,
}

/// Configuration for cleaning thresholds.
#[derive(Debug, Clone)]
pub struct CleaningConfig {
    /// Valid longitude range: [-180, 180].
    pub lon_range: (f64, f64),
    /// Valid latitude range: [-90, 90].
    pub lat_range: (f64, f64),
    /// Remove exact coordinate duplicates per species.
    pub remove_duplicates: bool,
    /// Flag records outside study area extent (if provided).
    pub study_area_extent: Option<Extent>,
}

#[derive(Debug, Clone)]
pub struct Extent {
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

impl Default for CleaningConfig {
    fn default() -> Self {
        Self {
            lon_range: (-180.0, 180.0),
            lat_range: (-90.0, 90.0),
            remove_duplicates: true,
            study_area_extent: None,
        }
    }
}

/// Clean a set of occurrence records: validate coordinates, detect duplicates,
/// flag issues. Returns a report and the cleaned (valid) records.
pub fn clean_occurrences(
    records: &[OccurrenceRecord],
    config: &CleaningConfig,
) -> (CleaningReport, Vec<OccurrenceRecord>) {
    let mut issues = Vec::new();
    let mut valid = Vec::new();
    let mut seen_coords: std::collections::HashSet<(&str, i64, i64)> =
        std::collections::HashSet::new();
    let mut duplicates_removed = 0u64;

    for rec in records {
        let mut record_issues = Vec::new();

        // Check for NaN/Inf
        if rec.longitude.is_nan() || rec.longitude.is_infinite() {
            record_issues.push(CleaningIssue {
                row_index: rec.row_index,
                code: "E-COORD-LON-NAN".to_string(),
                severity: IssueSeverity::Error,
                message: format!("Row {}: longitude is NaN or Inf", rec.row_index),
                suggested_fix: "Remove row or provide valid longitude.".to_string(),
            });
        }
        if rec.latitude.is_nan() || rec.latitude.is_infinite() {
            record_issues.push(CleaningIssue {
                row_index: rec.row_index,
                code: "E-COORD-LAT-NAN".to_string(),
                severity: IssueSeverity::Error,
                message: format!("Row {}: latitude is NaN or Inf", rec.row_index),
                suggested_fix: "Remove row or provide valid latitude.".to_string(),
            });
        }

        // Check coordinate range
        if !rec.longitude.is_nan()
            && (rec.longitude < config.lon_range.0 || rec.longitude > config.lon_range.1)
        {
            record_issues.push(CleaningIssue {
                row_index: rec.row_index,
                code: "E-COORD-LON-OUT-OF-RANGE".to_string(),
                severity: IssueSeverity::Error,
                message: format!(
                    "Row {}: longitude {} outside [{}, {}]",
                    rec.row_index, rec.longitude, config.lon_range.0, config.lon_range.1
                ),
                suggested_fix: "Check coordinate system. Values should be in decimal degrees."
                    .to_string(),
            });
        }
        if !rec.latitude.is_nan()
            && (rec.latitude < config.lat_range.0 || rec.latitude > config.lat_range.1)
        {
            record_issues.push(CleaningIssue {
                row_index: rec.row_index,
                code: "E-COORD-LAT-OUT-OF-RANGE".to_string(),
                severity: IssueSeverity::Error,
                message: format!(
                    "Row {}: latitude {} outside [{}, {}]",
                    rec.row_index, rec.latitude, config.lat_range.0, config.lat_range.1
                ),
                suggested_fix: "Check coordinate system. Values should be in decimal degrees."
                    .to_string(),
            });
        }

        // Check for (0,0) — likely missing data
        if rec.longitude == 0.0 && rec.latitude == 0.0 {
            record_issues.push(CleaningIssue {
                row_index: rec.row_index,
                code: "W-COORD-ZERO-NULL".to_string(),
                severity: IssueSeverity::Warning,
                message: format!(
                    "Row {}: coordinates are (0, 0), possibly null",
                    rec.row_index
                ),
                suggested_fix: "Verify if (0, 0) is a real location or missing data.".to_string(),
            });
        }

        // Check study area extent
        if let Some(ref extent) = config.study_area_extent {
            if rec.longitude < extent.xmin
                || rec.longitude > extent.xmax
                || rec.latitude < extent.ymin
                || rec.latitude > extent.ymax
            {
                record_issues.push(CleaningIssue {
                    row_index: rec.row_index,
                    code: "W-COORD-OUTSIDE-STUDY-AREA".to_string(),
                    severity: IssueSeverity::Warning,
                    message: format!(
                        "Row {}: ({}, {}) outside study area [{}, {}] x [{}, {}]",
                        rec.row_index,
                        rec.longitude,
                        rec.latitude,
                        extent.xmin,
                        extent.xmax,
                        extent.ymin,
                        extent.ymax
                    ),
                    suggested_fix: "Review if record should be excluded or study area expanded."
                        .to_string(),
                });
            }
        }

        // Check duplicates (round to 6 decimal places for comparison)
        let key = (
            rec.species.as_str(),
            (rec.longitude * 1_000_000.0).round() as i64,
            (rec.latitude * 1_000_000.0).round() as i64,
        );
        let mut is_duplicate = false;
        if config.remove_duplicates && record_issues.is_empty() {
            if seen_coords.contains(&key) {
                is_duplicate = true;
                duplicates_removed += 1;
                record_issues.push(CleaningIssue {
                    row_index: rec.row_index,
                    code: "I-COORD-DUPLICATE".to_string(),
                    severity: IssueSeverity::Info,
                    message: format!(
                        "Row {}: duplicate coordinates ({}, {})",
                        rec.row_index, rec.longitude, rec.latitude
                    ),
                    suggested_fix: "Duplicate will be removed.".to_string(),
                });
            } else {
                seen_coords.insert(key);
            }
        }

        let has_error = record_issues
            .iter()
            .any(|i| matches!(i.severity, IssueSeverity::Error));
        issues.extend(record_issues);

        if !has_error && !is_duplicate {
            valid.push(rec.clone());
        }
    }

    let total = records.len() as u64;
    let flagged = issues
        .iter()
        .filter(|i| matches!(i.severity, IssueSeverity::Warning))
        .count() as u64;

    (
        CleaningReport {
            total_records: total,
            valid_records: valid.len() as u64,
            flagged_records: flagged,
            removed_records: total - valid.len() as u64,
            issues,
            duplicates_removed,
        },
        valid,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rec(idx: u64, lon: f64, lat: f64) -> OccurrenceRecord {
        OccurrenceRecord {
            row_index: idx,
            species: "Test species".to_string(),
            longitude: lon,
            latitude: lat,
            extra: None,
        }
    }

    #[test]
    fn same_coordinates_different_species() {
        let mut rows = vec![make_rec(0, 40., 30.), make_rec(1, 40., 30.)];
        rows[1].species = "Other species".into();
        assert_eq!(
            clean_occurrences(&rows, &CleaningConfig::default()).1.len(),
            2
        );
    }

    #[test]
    fn test_valid_records() {
        let records = vec![make_rec(0, -73.0, 4.5), make_rec(1, -74.0, 5.0)];
        let config = CleaningConfig::default();
        let (report, valid) = clean_occurrences(&records, &config);
        assert_eq!(report.total_records, 2);
        assert_eq!(report.valid_records, 2);
        assert_eq!(report.removed_records, 0);
        assert_eq!(valid.len(), 2);
    }

    #[test]
    fn test_out_of_range_longitude() {
        let records = vec![make_rec(0, 200.0, 4.5)];
        let config = CleaningConfig::default();
        let (report, valid) = clean_occurrences(&records, &config);
        assert_eq!(report.valid_records, 0);
        assert_eq!(report.removed_records, 1);
        assert!(valid.is_empty());
        assert!(report
            .issues
            .iter()
            .any(|i| i.code == "E-COORD-LON-OUT-OF-RANGE"));
    }

    #[test]
    fn test_out_of_range_latitude() {
        let records = vec![make_rec(0, -73.0, 100.0)];
        let config = CleaningConfig::default();
        let (report, _valid) = clean_occurrences(&records, &config);
        assert_eq!(report.valid_records, 0);
        assert!(report
            .issues
            .iter()
            .any(|i| i.code == "E-COORD-LAT-OUT-OF-RANGE"));
    }

    #[test]
    fn test_nan_coordinates() {
        let records = vec![make_rec(0, f64::NAN, 4.5)];
        let config = CleaningConfig::default();
        let (report, _valid) = clean_occurrences(&records, &config);
        assert_eq!(report.valid_records, 0);
        assert!(report.issues.iter().any(|i| i.code == "E-COORD-LON-NAN"));
    }

    #[test]
    fn test_zero_coordinates_warning() {
        let records = vec![make_rec(0, 0.0, 0.0)];
        let config = CleaningConfig::default();
        let (report, _valid) = clean_occurrences(&records, &config);
        // (0,0) is a warning, not an error — record is kept
        assert_eq!(report.valid_records, 1);
        assert!(report.issues.iter().any(|i| i.code == "W-COORD-ZERO-NULL"));
    }

    #[test]
    fn test_study_area_extent() {
        let records = vec![make_rec(0, -73.0, 4.5), make_rec(1, 170.0, 80.0)];
        let config = CleaningConfig {
            study_area_extent: Some(Extent {
                xmin: -180.0,
                ymin: -90.0,
                xmax: -30.0,
                ymax: 60.0,
            }),
            ..Default::default()
        };
        let (report, _valid) = clean_occurrences(&records, &config);
        assert!(report
            .issues
            .iter()
            .any(|i| i.code == "W-COORD-OUTSIDE-STUDY-AREA"));
    }

    #[test]
    fn test_duplicate_detection() {
        let records = vec![
            make_rec(0, -73.0, 4.5),
            make_rec(1, -73.0, 4.5),
            make_rec(2, -74.0, 5.0),
        ];
        let config = CleaningConfig::default();
        let (report, valid) = clean_occurrences(&records, &config);
        assert_eq!(report.duplicates_removed, 1);
        assert_eq!(valid.len(), 2);
    }

    #[test]
    fn test_mixed_valid_invalid() {
        let records = vec![
            make_rec(0, -73.0, 4.5),   // valid
            make_rec(1, 200.0, 4.5),   // invalid lon
            make_rec(2, -74.0, 5.0),   // valid
            make_rec(3, -73.0, 100.0), // invalid lat
        ];
        let config = CleaningConfig::default();
        let (report, _valid) = clean_occurrences(&records, &config);
        assert_eq!(report.total_records, 4);
        assert_eq!(report.valid_records, 2);
        assert_eq!(report.removed_records, 2);
    }
}
