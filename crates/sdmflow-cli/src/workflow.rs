//! Workflow state management: incremental ODMAP accumulation.
//!
//! Each modeling step writes its results to `workflow_state.yaml`.
//! The report command reads this state to generate the final ODMAP report.
//! This ensures full data lineage traceability at any point in the workflow.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Workflow state file name.
const STATE_FILE: &str = "workflow_state.yaml";

/// Full workflow state, accumulated incrementally.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowState {
    pub schema_version: String,
    pub species: String,
    pub created_at: String,
    pub updated_at: String,
    pub current_stage: WorkflowStage,

    /// Global random seed, set once after import. All stochastic operations use this.
    pub global_seed: u64,

    // O — Occurrence
    pub occurrence: Option<OccurrenceState>,

    // D — Design
    pub design: Option<DesignState>,

    // M — Model
    pub model: Option<ModelState>,

    // A — Algorithm
    pub algorithm: Option<AlgorithmState>,

    // P — Projection
    pub projection: Option<ProjectionState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkflowStage {
    Initialized,
    Imported,
    Cleaned,
    CvConfigured,
    ModelTrained,
    EnsembleComplete,
    Projected,
    ReportGenerated,
}

// ── O: Occurrence ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OccurrenceState {
    pub source_path: String,
    pub total_records: u64,
    pub records_after_cleaning: Option<u64>,
    pub records_after_thinning: Option<u64>,
    pub coordinate_system: String,
    pub temporal_extent: Option<String>,
    pub cleaning_issues: Vec<String>,
    pub thinning_strategy: Option<String>,
    pub thinning_distance_km: Option<f64>,
    pub manifest_path: Option<String>,
    pub cleaned_csv_path: Option<String>,
}

// ── D: Design ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignState {
    pub study_area_description: Option<String>,
    pub study_area_source: String, // "auto_buffer" or "custom_shp"
    pub study_area_extent: Option<ExtentRecord>,
    pub study_area_shp_path: Option<String>,
    pub buffer_deg: Option<f64>,
    pub pa_strategy: Option<String>,
    pub pa_count: Option<u64>,
    pub cv_strategy: Option<String>,
    pub cv_folds: Option<u32>,
    pub block_size_m: Option<f64>,
    pub autocor_range_m: Option<f64>,
    pub cv_blocks_geojson_path: Option<String>,
    pub background_csv_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtentRecord {
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

// ── M: Model ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelState {
    pub models: Vec<ModelEntry>,
    pub ensemble_method: Option<String>,
    pub evaluation_metrics: Vec<String>,
    pub variable_importance_method: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    pub name: String,
    pub parameters: Option<serde_json::Value>,
    pub mean_auc: Option<f64>,
    pub mean_tss: Option<f64>,
    pub mean_kappa: Option<f64>,
    pub n_folds: Option<u32>,
    pub variable_importance: Option<Vec<(String, f64)>>,
    pub tuning_method: Option<String>,
    pub best_params: Option<serde_json::Value>,
}

// ── A: Algorithm ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlgorithmState {
    pub algorithms: Vec<AlgorithmEntry>,
    pub java_version: Option<String>,
    pub maxent_jar_path: Option<String>,
    pub maxent_jar_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlgorithmEntry {
    pub name: String,
    pub package: Option<String>,
    pub version: Option<String>,
    pub parameters: Option<serde_json::Value>,
}

// ── P: Projection ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionState {
    pub current_climate: Option<String>,
    pub future_scenarios: Vec<ScenarioEntry>,
    pub projection_type: Option<String>,
    pub extrapolation_mask: Option<bool>,
    pub mess_computed: Option<bool>,
    pub exdet_computed: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioEntry {
    pub scenario: String,
    pub time_period: Option<String>,
    pub climate_data_source: Option<String>,
    pub suitable_area_km2: Option<f64>,
    pub change_from_current_pct: Option<f64>,
    pub centroid_shift_km: Option<f64>,
    pub output_path: Option<String>,
}

// ── State management ──────────────────────────────────────────────────────────

impl WorkflowState {
    /// Create a new workflow state.
    pub fn new(species: &str) -> Self {
        let now = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        Self {
            schema_version: "1.0.0".to_string(),
            species: species.to_string(),
            created_at: now.clone(),
            updated_at: now,
            current_stage: WorkflowStage::Initialized,
            global_seed: 42,
            occurrence: None,
            design: None,
            model: None,
            algorithm: None,
            projection: None,
        }
    }

    /// Prompt user for global random seed. Called right after import.
    pub fn prompt_seed(&mut self) {
        use std::io::{self, Write as _};

        println!("\n=== Random Seed Configuration ===");
        println!(
            "All stochastic operations (CV, PA, thinning, model training) will use this seed."
        );
        println!("Set a fixed seed for reproducibility, or press Enter for default.");
        print!("Random seed [42]: ");
        io::stdout().flush().ok();

        let mut input = String::new();
        io::stdin().read_line(&mut input).ok();
        if let Ok(seed) = input.trim().parse::<u64>() {
            if seed > 0 {
                self.global_seed = seed;
            }
        }

        println!("Global seed set to: {}", self.global_seed);
        self.touch();
    }

    /// Load state from file, or create new if not found.
    pub fn load_or_create(dir: &Path, species: &str) -> Self {
        let path = dir.join(STATE_FILE);
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(&path) {
                if let Ok(state) = serde_yaml::from_str(&content) {
                    return state;
                }
            }
        }
        Self::new(species)
    }

    /// Save state to file.
    pub fn save(&self, dir: &Path) -> Result<PathBuf, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create dir: {e}"))?;
        let path = dir.join(STATE_FILE);
        let yaml = serde_yaml::to_string(self).map_err(|e| format!("YAML error: {e}"))?;
        std::fs::write(&path, yaml).map_err(|e| format!("Write error: {e}"))?;
        Ok(path)
    }

    /// Update the timestamp.
    pub fn touch(&mut self) {
        self.updated_at = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
    }
}

// ── Step update functions ─────────────────────────────────────────────────────

/// Update state after import step.
#[allow(clippy::too_many_arguments)]
pub fn update_after_import(
    state: &mut WorkflowState,
    source_path: &str,
    total_records: u64,
    coordinate_system: &str,
    manifest_path: &str,
) {
    state.occurrence = Some(OccurrenceState {
        source_path: source_path.to_string(),
        total_records,
        records_after_cleaning: None,
        records_after_thinning: None,
        coordinate_system: coordinate_system.to_string(),
        temporal_extent: None,
        cleaning_issues: vec![],
        thinning_strategy: None,
        thinning_distance_km: None,
        manifest_path: Some(manifest_path.to_string()),
        cleaned_csv_path: None,
    });
    state.current_stage = WorkflowStage::Imported;
    state.touch();
}

/// Update state after clean step.
pub fn update_after_clean(
    state: &mut WorkflowState,
    records_after_cleaning: u64,
    records_after_thinning: Option<u64>,
    thinning_strategy: Option<String>,
    thinning_distance_km: Option<f64>,
    cleaning_issues: Vec<String>,
    cleaned_csv_path: &str,
) {
    if let Some(ref mut occ) = state.occurrence {
        occ.records_after_cleaning = Some(records_after_cleaning);
        occ.records_after_thinning = records_after_thinning;
        occ.thinning_strategy = thinning_strategy;
        occ.thinning_distance_km = thinning_distance_km;
        occ.cleaning_issues = cleaning_issues;
        occ.cleaned_csv_path = Some(cleaned_csv_path.to_string());
    }
    state.current_stage = WorkflowStage::Cleaned;
    state.touch();
}

/// Update state after CV/PA configuration.
#[allow(clippy::too_many_arguments)]
pub fn update_after_cv(
    state: &mut WorkflowState,
    cv_strategy: &str,
    cv_folds: u32,
    block_size_m: Option<f64>,
    autocor_range_m: Option<f64>,
    pa_strategy: &str,
    pa_count: u64,
    study_area_source: &str,
    buffer_deg: Option<f64>,
    study_area_shp: Option<String>,
    cv_blocks_geojson: Option<String>,
    background_csv: Option<String>,
) {
    state.design = Some(DesignState {
        study_area_description: None,
        study_area_source: study_area_source.to_string(),
        study_area_extent: None,
        study_area_shp_path: study_area_shp,
        buffer_deg,
        pa_strategy: Some(pa_strategy.to_string()),
        pa_count: Some(pa_count),
        cv_strategy: Some(cv_strategy.to_string()),
        cv_folds: Some(cv_folds),
        block_size_m,
        autocor_range_m,
        cv_blocks_geojson_path: cv_blocks_geojson,
        background_csv_path: background_csv,
    });
    state.current_stage = WorkflowStage::CvConfigured;
    state.touch();
}

/// Update state after model training.
#[allow(clippy::too_many_arguments)]
pub fn update_after_train(
    state: &mut WorkflowState,
    model_name: &str,
    parameters: Option<serde_json::Value>,
    mean_auc: f64,
    mean_tss: f64,
    mean_kappa: f64,
    n_folds: u32,
    variable_importance: Option<Vec<(String, f64)>>,
    tuning_method: Option<String>,
    best_params: Option<serde_json::Value>,
) {
    let entry = ModelEntry {
        name: model_name.to_string(),
        parameters,
        mean_auc: Some(mean_auc),
        mean_tss: Some(mean_tss),
        mean_kappa: Some(mean_kappa),
        n_folds: Some(n_folds),
        variable_importance,
        tuning_method,
        best_params,
    };

    match state.model {
        Some(ref mut m) => {
            m.models.push(entry);
        }
        None => {
            state.model = Some(ModelState {
                models: vec![entry],
                ensemble_method: None,
                evaluation_metrics: vec!["AUC".to_string(), "TSS".to_string(), "Kappa".to_string()],
                variable_importance_method: None,
            });
        }
    }
    state.current_stage = WorkflowStage::ModelTrained;
    state.touch();
}

/// Update state after ensemble.
pub fn update_after_ensemble(state: &mut WorkflowState, ensemble_method: &str) {
    if let Some(ref mut m) = state.model {
        m.ensemble_method = Some(ensemble_method.to_string());
    }
    state.current_stage = WorkflowStage::EnsembleComplete;
    state.touch();
}

/// Update state after projection.
#[allow(clippy::too_many_arguments)]
pub fn update_after_projection(
    state: &mut WorkflowState,
    scenario: &str,
    time_period: Option<String>,
    climate_data_source: Option<String>,
    suitable_area_km2: Option<f64>,
    change_from_current_pct: Option<f64>,
    centroid_shift_km: Option<f64>,
    output_path: Option<String>,
) {
    let entry = ScenarioEntry {
        scenario: scenario.to_string(),
        time_period,
        climate_data_source,
        suitable_area_km2,
        change_from_current_pct,
        centroid_shift_km,
        output_path,
    };

    match state.projection {
        Some(ref mut p) => {
            p.future_scenarios.push(entry);
        }
        None => {
            state.projection = Some(ProjectionState {
                current_climate: None,
                future_scenarios: vec![entry],
                projection_type: None,
                extrapolation_mask: None,
                mess_computed: None,
                exdet_computed: None,
            });
        }
    }
    state.current_stage = WorkflowStage::Projected;
    state.touch();
}

/// Convert workflow state to ODMAP audit for report generation.
pub fn state_to_odmap(state: &WorkflowState) -> crate::odmap::OdmapAudit {
    use crate::odmap::*;

    let mut audit = new_audit(&state.species, &state.updated_at);

    // O
    if let Some(ref occ) = state.occurrence {
        audit.occurrence.total_records = occ.total_records;
        audit.occurrence.records_after_cleaning =
            occ.records_after_cleaning.unwrap_or(occ.total_records);
        audit.occurrence.records_after_thinning = occ
            .records_after_thinning
            .unwrap_or(occ.records_after_cleaning.unwrap_or(occ.total_records));
        audit.occurrence.coordinate_system = occ.coordinate_system.clone();
        audit.occurrence.temporal_extent = occ.temporal_extent.clone();
        audit.occurrence.cleaning_issues = occ.cleaning_issues.clone();
        audit.occurrence.thinning_strategy = occ.thinning_strategy.clone();
        audit.occurrence.thinning_distance_km = occ.thinning_distance_km;
    }

    // D
    if let Some(ref design) = state.design {
        audit.design.study_area_description = design.study_area_description.clone();
        if let Some(ref ext) = design.study_area_extent {
            audit.design.study_area_extent = Some(crate::odmap::ExtentRecord {
                xmin: ext.xmin,
                ymin: ext.ymin,
                xmax: ext.xmax,
                ymax: ext.ymax,
            });
        }
        audit.design.pa_strategy = design.pa_strategy.clone();
        audit.design.pa_count = design.pa_count;
        audit.design.cv_strategy = design.cv_strategy.clone();
        audit.design.cv_folds = design.cv_folds;
    }

    // M
    if let Some(ref model) = state.model {
        audit.model.evaluation_metrics = model.evaluation_metrics.clone();
        audit.model.ensemble_method = model.ensemble_method.clone();
        audit.model.variable_importance_method = model.variable_importance_method.clone();
        if let Some(first) = model.models.first() {
            audit.model.tuning_method = first.tuning_method.clone();
        }
    }

    // A
    if let Some(ref algo) = state.algorithm {
        audit.algorithm.algorithms = algo
            .algorithms
            .iter()
            .map(|a| AlgorithmEntry {
                name: a.name.clone(),
                package: a.package.clone(),
                version: a.version.clone(),
                parameters: a.parameters.clone(),
            })
            .collect();
    }

    // P
    if let Some(ref proj) = state.projection {
        audit.projection.current_climate = proj.current_climate.clone();
        audit.projection.future_scenarios = proj
            .future_scenarios
            .iter()
            .map(|s| ScenarioEntry {
                scenario: s.scenario.clone(),
                time_period: s.time_period.clone(),
                climate_data_source: s.climate_data_source.clone(),
            })
            .collect();
        audit.projection.projection_type = proj.projection_type.clone();
        audit.projection.extrapolation_mask = proj.extrapolation_mask;
    }

    audit
}

/// Print workflow progress summary.
pub fn print_progress(state: &WorkflowState) {
    println!("=== Workflow Progress: {} ===\n", state.species);

    let current = &state.current_stage;
    let stage_order = [
        WorkflowStage::Initialized,
        WorkflowStage::Imported,
        WorkflowStage::Cleaned,
        WorkflowStage::CvConfigured,
        WorkflowStage::ModelTrained,
        WorkflowStage::EnsembleComplete,
        WorkflowStage::Projected,
        WorkflowStage::ReportGenerated,
    ];
    let current_idx = stage_order.iter().position(|s| s == current).unwrap_or(0);

    let labels = [
        "Import", "Clean", "CV/PA", "Train", "Ensemble", "Project", "Report",
    ];
    for (i, label) in labels.iter().enumerate() {
        let status = if i < current_idx {
            "✓"
        } else if i == current_idx {
            "→"
        } else {
            "○"
        };
        println!("  {} {}", status, label);
    }

    // Print current data
    if let Some(ref occ) = state.occurrence {
        println!("\nO: {} records", occ.total_records);
        if let Some(cleaned) = occ.records_after_cleaning {
            println!("   After cleaning: {}", cleaned);
        }
        if let Some(thinned) = occ.records_after_thinning {
            println!("   After thinning: {}", thinned);
        }
    }
    if let Some(ref design) = state.design {
        if let Some(ref cv) = design.cv_strategy {
            println!("\nD: CV={}, {} folds", cv, design.cv_folds.unwrap_or(0));
        }
        if let Some(ref pa) = design.pa_strategy {
            println!("   PA={}, {} points", pa, design.pa_count.unwrap_or(0));
        }
    }
    if let Some(ref model) = state.model {
        println!("\nM: {} models trained", model.models.len());
        for m in &model.models {
            if let Some(auc) = m.mean_auc {
                println!(
                    "   {}: AUC={:.3}, TSS={:.3}",
                    m.name,
                    auc,
                    m.mean_tss.unwrap_or(0.0)
                );
            }
        }
    }
    if let Some(ref proj) = state.projection {
        println!("\nP: {} scenarios", proj.future_scenarios.len());
    }

    println!("\nState file: workflow_state.yaml");
    println!("Last updated: {}", state.updated_at);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_workflow_state() {
        let state = WorkflowState::new("Tuta absoluta");
        assert_eq!(state.species, "Tuta absoluta");
        assert_eq!(state.current_stage, WorkflowStage::Initialized);
        assert!(state.occurrence.is_none());
    }

    #[test]
    fn test_update_after_import() {
        let mut state = WorkflowState::new("Test sp");
        update_after_import(&mut state, "data.csv", 1000, "EPSG:4326", "manifest.yaml");

        assert_eq!(state.current_stage, WorkflowStage::Imported);
        let occ = state.occurrence.as_ref().unwrap();
        assert_eq!(occ.total_records, 1000);
        assert_eq!(occ.coordinate_system, "EPSG:4326");
    }

    #[test]
    fn test_update_after_clean() {
        let mut state = WorkflowState::new("Test sp");
        update_after_import(&mut state, "data.csv", 1000, "EPSG:4326", "manifest.yaml");
        update_after_clean(
            &mut state,
            800,
            Some(500),
            Some("DistanceBased".to_string()),
            Some(10.0),
            vec!["I-COORD-DUPLICATE".to_string()],
            "cleaned.csv",
        );

        assert_eq!(state.current_stage, WorkflowStage::Cleaned);
        let occ = state.occurrence.as_ref().unwrap();
        assert_eq!(occ.records_after_cleaning, Some(800));
        assert_eq!(occ.records_after_thinning, Some(500));
    }

    #[test]
    fn test_update_after_cv() {
        let mut state = WorkflowState::new("Test sp");
        update_after_cv(
            &mut state,
            "ClusterSpatial",
            5,
            Some(200000.0),
            None,
            "Random",
            10000,
            "auto_buffer",
            Some(0.5),
            None,
            None,
            None,
        );

        assert_eq!(state.current_stage, WorkflowStage::CvConfigured);
        let design = state.design.as_ref().unwrap();
        assert_eq!(design.cv_strategy, Some("ClusterSpatial".to_string()));
        assert_eq!(design.cv_folds, Some(5));
    }

    #[test]
    fn test_update_after_train() {
        let mut state = WorkflowState::new("Test sp");
        update_after_train(
            &mut state,
            "GLM",
            None,
            0.85,
            0.6,
            0.5,
            5,
            Some(vec![("bio1".to_string(), 0.35)]),
            None,
            None,
        );

        assert_eq!(state.current_stage, WorkflowStage::ModelTrained);
        let model = state.model.as_ref().unwrap();
        assert_eq!(model.models.len(), 1);
        assert_eq!(model.models[0].mean_auc, Some(0.85));
    }

    #[test]
    fn test_multiple_models() {
        let mut state = WorkflowState::new("Test sp");
        update_after_train(&mut state, "GLM", None, 0.85, 0.6, 0.5, 5, None, None, None);
        update_after_train(&mut state, "RF", None, 0.90, 0.7, 0.6, 5, None, None, None);

        let model = state.model.as_ref().unwrap();
        assert_eq!(model.models.len(), 2);
        assert_eq!(model.models[0].name, "GLM");
        assert_eq!(model.models[1].name, "RF");
    }

    #[test]
    fn test_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = WorkflowState::new("Test sp");
        update_after_import(&mut state, "data.csv", 1000, "EPSG:4326", "manifest.yaml");
        state.save(dir.path()).unwrap();

        let loaded = WorkflowState::load_or_create(dir.path(), "Test sp");
        assert_eq!(loaded.species, "Test sp");
        assert_eq!(loaded.current_stage, WorkflowStage::Imported);
        assert_eq!(loaded.occurrence.as_ref().unwrap().total_records, 1000);
    }

    #[test]
    fn test_full_workflow_progression() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = WorkflowState::new("Tuta absoluta");

        // Import
        update_after_import(
            &mut state,
            "occurrences.csv",
            1035,
            "EPSG:4326",
            "manifest.yaml",
        );
        state.save(dir.path()).unwrap();

        // Clean
        update_after_clean(
            &mut state,
            618,
            Some(222),
            Some("DistanceBased".to_string()),
            Some(10.0),
            vec![],
            "cleaned.csv",
        );
        state.save(dir.path()).unwrap();

        // CV
        update_after_cv(
            &mut state,
            "ClusterSpatial",
            5,
            Some(200000.0),
            None,
            "Random",
            10000,
            "auto_buffer",
            Some(0.5),
            None,
            Some("cv_blocks.geojson".to_string()),
            Some("background.csv".to_string()),
        );
        state.save(dir.path()).unwrap();

        // Train
        update_after_train(
            &mut state,
            "GLM",
            None,
            0.85,
            0.6,
            0.5,
            5,
            Some(vec![("bio1".to_string(), 0.35)]),
            None,
            None,
        );
        update_after_train(
            &mut state,
            "RF",
            None,
            0.90,
            0.7,
            0.6,
            5,
            Some(vec![("bio1".to_string(), 0.30)]),
            None,
            None,
        );
        state.save(dir.path()).unwrap();

        // Ensemble
        update_after_ensemble(&mut state, "EMwmean");
        state.save(dir.path()).unwrap();

        // Projection
        update_after_projection(
            &mut state,
            "SSP245",
            Some("2041-2060".to_string()),
            Some("WorldClim".to_string()),
            Some(1500000.0),
            Some(-12.5),
            Some(150.0),
            Some("projection_ssp245.tif".to_string()),
        );
        state.save(dir.path()).unwrap();

        // Verify final state
        let loaded = WorkflowState::load_or_create(dir.path(), "Tuta absoluta");
        assert_eq!(loaded.current_stage, WorkflowStage::Projected);
        assert!(loaded.occurrence.is_some());
        assert!(loaded.design.is_some());
        assert!(loaded.model.is_some());
        assert!(loaded.projection.is_some());
        assert_eq!(loaded.model.as_ref().unwrap().models.len(), 2);
        assert_eq!(
            loaded.projection.as_ref().unwrap().future_scenarios.len(),
            1
        );
    }

    #[test]
    fn test_state_to_odmap() {
        let mut state = WorkflowState::new("Tuta absoluta");
        update_after_import(
            &mut state,
            "occurrences.csv",
            1035,
            "EPSG:4326",
            "manifest.yaml",
        );
        update_after_clean(
            &mut state,
            618,
            Some(222),
            Some("DistanceBased".to_string()),
            Some(10.0),
            vec![],
            "cleaned.csv",
        );

        let odmap = state_to_odmap(&state);
        assert_eq!(odmap.species, "Tuta absoluta");
        assert_eq!(odmap.occurrence.total_records, 1035);
        assert_eq!(odmap.occurrence.records_after_cleaning, 618);
        assert_eq!(odmap.occurrence.records_after_thinning, 222);
    }
}
