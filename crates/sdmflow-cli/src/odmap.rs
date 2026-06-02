/// ODMAP audit table generation for provenance tracking.
///
/// ODMAP = Occurrence, Design, Model, Algorithm, Projection
/// A standardized framework for SDM reporting (Zurell et al. 2020).
use serde::{Deserialize, Serialize};

/// Full ODMAP audit record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OdmapAudit {
    pub schema_version: String,
    pub generated_at: String,
    pub species: String,
    pub occurrence: OccurrenceSection,
    pub design: DesignSection,
    pub model: ModelSection,
    pub algorithm: AlgorithmSection,
    pub projection: ProjectionSection,
}

/// O — Occurrence data.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OccurrenceSection {
    pub total_records: u64,
    pub records_after_cleaning: u64,
    pub records_after_thinning: u64,
    pub coordinate_system: String,
    pub temporal_extent: Option<String>,
    pub cleaning_issues: Vec<String>,
    pub thinning_strategy: Option<String>,
    pub thinning_distance_km: Option<f64>,
}

/// D — Design (study area, PA strategy, CV).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignSection {
    pub study_area_description: Option<String>,
    pub study_area_extent: Option<ExtentRecord>,
    pub pa_strategy: Option<String>,
    pub pa_count: Option<u64>,
    pub cv_strategy: Option<String>,
    pub cv_folds: Option<u32>,
}

/// M — Model (tuning, settings).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSection {
    pub tuning_method: Option<String>,
    pub evaluation_metrics: Vec<String>,
    pub ensemble_method: Option<String>,
    pub variable_importance_method: Option<String>,
}

/// A — Algorithm(s) used.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlgorithmSection {
    pub algorithms: Vec<AlgorithmEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlgorithmEntry {
    pub name: String,
    pub package: Option<String>,
    pub version: Option<String>,
    pub parameters: Option<serde_json::Value>,
}

/// P — Projection (scenarios, time periods).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionSection {
    pub current_climate: Option<String>,
    pub future_scenarios: Vec<ScenarioEntry>,
    pub projection_type: Option<String>,
    pub extrapolation_mask: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioEntry {
    pub scenario: String,
    pub time_period: Option<String>,
    pub climate_data_source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtentRecord {
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

/// Generate an empty ODMAP audit template.
pub fn new_audit(species: &str, generated_at: &str) -> OdmapAudit {
    OdmapAudit {
        schema_version: "1.0.0".to_string(),
        generated_at: generated_at.to_string(),
        species: species.to_string(),
        occurrence: OccurrenceSection {
            total_records: 0,
            records_after_cleaning: 0,
            records_after_thinning: 0,
            coordinate_system: "EPSG:4326".to_string(),
            temporal_extent: None,
            cleaning_issues: vec![],
            thinning_strategy: None,
            thinning_distance_km: None,
        },
        design: DesignSection {
            study_area_description: None,
            study_area_extent: None,
            pa_strategy: None,
            pa_count: None,
            cv_strategy: None,
            cv_folds: None,
        },
        model: ModelSection {
            tuning_method: None,
            evaluation_metrics: vec![],
            ensemble_method: None,
            variable_importance_method: None,
        },
        algorithm: AlgorithmSection {
            algorithms: vec![],
        },
        projection: ProjectionSection {
            current_climate: None,
            future_scenarios: vec![],
            projection_type: None,
            extrapolation_mask: None,
        },
    }
}

/// Serialize ODMAP audit to YAML.
pub fn to_yaml(audit: &OdmapAudit) -> Result<String, String> {
    serde_yaml::to_string(audit).map_err(|e| format!("YAML serialization error: {e}"))
}

/// Serialize ODMAP audit to JSON.
#[allow(dead_code)]
pub fn to_json(audit: &OdmapAudit) -> Result<String, String> {
    serde_json::to_string_pretty(audit).map_err(|e| format!("JSON serialization error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_audit() {
        let audit = new_audit("Tuta absoluta", "2026-06-01T12:00:00+08:00");
        assert_eq!(audit.species, "Tuta absoluta");
        assert_eq!(audit.schema_version, "1.0.0");
        assert_eq!(audit.occurrence.coordinate_system, "EPSG:4326");
    }

    #[test]
    fn test_to_yaml() {
        let audit = new_audit("Test sp", "2026-01-01T00:00:00Z");
        let yaml = to_yaml(&audit).unwrap();
        assert!(yaml.contains("species: Test sp"));
        assert!(yaml.contains("schemaVersion: 1.0.0"));
    }

    #[test]
    fn test_to_json() {
        let audit = new_audit("Test sp", "2026-01-01T00:00:00Z");
        let json = to_json(&audit).unwrap();
        assert!(json.contains("\"species\": \"Test sp\""));
    }

    #[test]
    fn test_serialize_deserialize() {
        let audit = new_audit("Test sp", "2026-01-01T00:00:00Z");
        let json = serde_json::to_string(&audit).unwrap();
        let _: OdmapAudit = serde_json::from_str(&json).unwrap();
    }
}
