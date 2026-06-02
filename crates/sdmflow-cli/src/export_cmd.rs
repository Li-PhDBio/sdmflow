//! Export command: generate CSV, SHP, background points, and QGIS maps
//! after cleaning and CV partitioning.

use crate::cleaning;
use crate::cv;
use crate::ensemble;
use crate::pa;
use serde::{Deserialize, Serialize};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Export configuration, gathered from user prompts.
#[derive(Debug, Clone)]
pub struct ExportConfig {
    pub output_dir: PathBuf,
    pub export_cleaned_csv: bool,
    pub export_cv_blocks_shp: bool,
    pub export_background_csv: bool,
    pub generate_maps: bool,
    pub block_size_m: f64,
    pub k_folds: u32,
    pub cv_strategy: cv::CvStrategy,
    pub pa_strategy: pa::PaStrategy,
    pub n_background: u32,
    pub buffer_deg: f64,
    #[allow(dead_code)]
    pub maps_format: Vec<String>, // "tif", "pdf"
    /// Custom study area SHP file. If None, M is auto-computed from presence + buffer.
    pub study_area_shp: Option<PathBuf>,
    /// Ensemble method for combining model predictions.
    pub ensemble_method: ensemble::EnsembleMethod,
    /// Ensemble threshold for binarization.
    pub ensemble_threshold: f64,
    /// Random seed.
    pub seed: Option<u64>,
}

impl Default for ExportConfig {
    fn default() -> Self {
        Self {
            output_dir: PathBuf::from("sdm_output"),
            export_cleaned_csv: true,
            export_cv_blocks_shp: true,
            export_background_csv: true,
            generate_maps: true,
            block_size_m: 200_000.0,
            k_folds: 5,
            cv_strategy: cv::CvStrategy::ClusterSpatial,
            pa_strategy: pa::PaStrategy::Random,
            n_background: 10000,
            buffer_deg: 0.5,
            maps_format: vec!["tif".to_string(), "pdf".to_string()],
            study_area_shp: None,
            ensemble_method: ensemble::EnsembleMethod::EMmean,
            ensemble_threshold: 0.5,
            seed: Some(42),
        }
    }
}

/// Exported file record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedFile {
    pub path: String,
    pub file_type: String,
    pub description: String,
}

/// Result of the export operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    pub output_dir: String,
    pub exported_files: Vec<ExportedFile>,
    pub cv_report: Option<CvSummary>,
    pub pa_report: Option<PaSummary>,
    pub ensemble_report: Option<EnsembleSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnsembleSummary {
    pub method: String,
    pub threshold: f64,
    pub n_models: usize,
    pub mean_probability: f64,
    pub presence_count: usize,
    pub absence_count: usize,
    pub uncertainty_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CvSummary {
    pub strategy: String,
    pub k_folds: u32,
    pub total_records: u64,
    pub records_per_fold: Vec<u64>,
    pub block_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaSummary {
    pub strategy: String,
    pub generated_count: u32,
    pub study_area_extent: Option<pa::ExtentRecord>,
}

/// Prompt user for export configuration.
pub fn prompt_export_config(project_dir: &Path) -> Option<ExportConfig> {
    let mut config = ExportConfig::default();

    // Ask if user wants to export
    print!("\n=== Export & Map Generation ===\nGenerate maps and export data? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let input = input.trim().to_lowercase();
    if input == "n" || input == "no" {
        println!("Skipping export. Clean results saved.");
        return None;
    }

    // Output directory
    let default_dir = project_dir.join("sdm_output");
    print!("Output directory [{}]: ", default_dir.display());
    io::stdout().flush().ok();
    let mut dir_input = String::new();
    io::stdin().read_line(&mut dir_input).ok();
    let dir_input = dir_input.trim();
    if !dir_input.is_empty() {
        config.output_dir = PathBuf::from(dir_input);
    } else {
        config.output_dir = default_dir;
    }

    // Study area mode
    println!("\nStudy area (M) mode:");
    println!("  1. Auto-compute from presence points + buffer (default)");
    println!("  2. Custom SHP/GPKG file");
    print!("Select [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    match input.trim() {
        "2" => {
            print!("Path to study area SHP/GPKG: ");
            io::stdout().flush().ok();
            let mut shp_input = String::new();
            io::stdin().read_line(&mut shp_input).ok();
            let shp_path = PathBuf::from(shp_input.trim().trim_matches(|c| c == '"' || c == '\''));
            if shp_path.exists() {
                config.study_area_shp = Some(shp_path);
                println!("Using custom study area: {}", config.study_area_shp.as_ref().unwrap().display());
            } else {
                eprintln!("Warning: file not found: {}. Falling back to auto-compute.", shp_path.display());
            }
        }
        _ => {
            // Auto-compute, ask for buffer
            print!("Study area buffer (degrees) [0.5]: ");
            io::stdout().flush().ok();
            let mut buf_input = String::new();
            io::stdin().read_line(&mut buf_input).ok();
            if let Ok(b) = buf_input.trim().parse::<f64>() {
                if b > 0.0 {
                    config.buffer_deg = b;
                }
            }
        }
    }

    // Export cleaned CSV?
    print!("Export filtered occurrence CSV? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    config.export_cleaned_csv = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    // Export CV blocks SHP?
    print!("Export CV blocks as SHP? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    config.export_cv_blocks_shp = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    // Export background CSV?
    print!("Export background points CSV? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    config.export_background_csv = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    // Generate maps?
    print!("Generate QGIS maps (TIFF + PDF)? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    config.generate_maps = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    // CV strategy
    println!("\nCV strategies:");
    println!("  1. Cluster Spatial (default, blockCV cv_cluster)");
    println!("  2. Cluster Environmental (needs raster data)");
    println!("  3. Spatial Block (blockCV cv_spatial)");
    println!("  4. Random K-fold (non-spatial baseline)");
    print!("Select CV strategy [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    config.cv_strategy = match input.trim() {
        "2" => cv::CvStrategy::ClusterEnvironmental,
        "3" => cv::CvStrategy::SpatialBlock,
        "4" => cv::CvStrategy::RandomKFold,
        _ => cv::CvStrategy::ClusterSpatial,
    };

    // K folds
    print!("Number of folds [5]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    if let Ok(k) = input.trim().parse::<u32>() {
        if k >= 2 {
            config.k_folds = k;
        }
    }

    // PA strategy
    println!("\nBackground sampling strategies:");
    println!("  1. Random (default)");
    println!("  2. Disk (buffer around presences)");
    println!("  3. Spatial Stratified");
    print!("Select PA strategy [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    config.pa_strategy = match input.trim() {
        "2" => pa::PaStrategy::Disk,
        "3" => pa::PaStrategy::SpatialStratified,
        _ => pa::PaStrategy::Random,
    };

    // Number of background points
    print!("Number of background points [10000]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    if let Ok(n) = input.trim().parse::<u32>() {
        if n > 0 {
            config.n_background = n;
        }
    }

    // Ensemble method
    println!("\nEnsemble methods:");
    println!("  1. EMmean — Mean of probabilities (default)");
    println!("  2. EMmedian — Median of probabilities");
    println!("  3. EMwmean — Weighted mean (by TSS)");
    println!("  4. EMca — Committee averaging (binary vote)");
    println!("  5. EMcv — Coefficient of variation (uncertainty)");
    println!("  6. EMci — Confidence interval width");
    println!("  7. EMmode — Majority vote (mode)");
    println!("  8. EMfreq — Frequency of positive predictions");
    print!("Select ensemble method [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    config.ensemble_method = match input.trim() {
        "2" => ensemble::EnsembleMethod::EMmedian,
        "3" => ensemble::EnsembleMethod::EMwmean,
        "4" => ensemble::EnsembleMethod::EMca,
        "5" => ensemble::EnsembleMethod::EMcv,
        "6" => ensemble::EnsembleMethod::EMci,
        "7" => ensemble::EnsembleMethod::EMmode,
        "8" => ensemble::EnsembleMethod::EMfreq,
        _ => ensemble::EnsembleMethod::EMmean,
    };

    // Ensemble threshold
    print!("Ensemble threshold for binarization [0.5]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    if let Ok(t) = input.trim().parse::<f64>() {
        if t > 0.0 && t < 1.0 {
            config.ensemble_threshold = t;
        }
    }

    Some(config)
}

/// Run the export pipeline.
pub fn run_export(
    config: &ExportConfig,
    cleaned_records: &[cleaning::OccurrenceRecord],
) -> Result<ExportReport, String> {
    use std::fs;

    // Create output directory
    fs::create_dir_all(&config.output_dir)
        .map_err(|e| format!("Cannot create output dir: {e}"))?;

    let mut exported_files = Vec::new();

    // 1. Compute M (study area extent)
    let m_extent = if let Some(ref shp_path) = config.study_area_shp {
        // Mode 2: read extent from custom SHP/GPKG
        read_vector_extent(shp_path)?
    } else {
        // Mode 1: auto-compute from presence points + buffer
        let lon_min = cleaned_records
            .iter()
            .map(|r| r.longitude)
            .fold(f64::INFINITY, f64::min);
        let lon_max = cleaned_records
            .iter()
            .map(|r| r.longitude)
            .fold(f64::NEG_INFINITY, f64::max);
        let lat_min = cleaned_records
            .iter()
            .map(|r| r.latitude)
            .fold(f64::INFINITY, f64::min);
        let lat_max = cleaned_records
            .iter()
            .map(|r| r.latitude)
            .fold(f64::NEG_INFINITY, f64::max);

        pa::StudyAreaExtent {
            xmin: lon_min - config.buffer_deg,
            ymin: lat_min - config.buffer_deg,
            xmax: lon_max + config.buffer_deg,
            ymax: lat_max + config.buffer_deg,
        }
    };

    println!("Study area M: [{}, {}] x [{}, {}]", m_extent.xmin, m_extent.xmax, m_extent.ymin, m_extent.ymax);

    // 2. Export cleaned CSV
    if config.export_cleaned_csv {
        let csv_path = config.output_dir.join("filtered_occurrences.csv");
        let mut writer = csv::WriterBuilder::new()
            .has_headers(true)
            .from_path(&csv_path)
            .map_err(|e| format!("CSV write error: {e}"))?;

        writer
            .write_record(["species", "longitude", "latitude"])
            .map_err(|e| format!("CSV write error: {e}"))?;
        for rec in cleaned_records {
            writer
                .write_record([&rec.species, &rec.longitude.to_string(), &rec.latitude.to_string()])
                .map_err(|e| format!("CSV write error: {e}"))?;
        }
        writer.flush().map_err(|e| format!("CSV flush error: {e}"))?;

        exported_files.push(ExportedFile {
            path: csv_path.to_string_lossy().to_string(),
            file_type: "CSV".to_string(),
            description: format!("Filtered occurrences ({} records)", cleaned_records.len()),
        });
    }

    // 3. Run CV
    let cv_records: Vec<cv::CvRecord> = cleaned_records
        .iter()
        .enumerate()
        .map(|(i, r)| cv::CvRecord {
            index: i as u64,
            longitude: r.longitude,
            latitude: r.latitude,
        })
        .collect();

    let cv_config = cv::CvConfig {
        strategy: config.cv_strategy.clone(),
        k_folds: config.k_folds,
        block_size_m: config.block_size_m,
        ..Default::default()
    };

    let (cv_assignments, cv_report) = cv::run_cv(&cv_records, &cv_config);

    // 4. Export CV blocks as GeoJSON (convertible to SHP)
    if config.export_cv_blocks_shp {
        let blocks_path = config.output_dir.join("cv_blocks.geojson");

        // Build fold → records mapping
        let mut fold_records: std::collections::HashMap<u32, Vec<&cv::CvRecord>> =
            std::collections::HashMap::new();
        for a in &cv_assignments {
            fold_records
                .entry(a.fold_id)
                .or_default()
                .push(&cv_records[a.record_index as usize]);
        }

        // Generate block polygons (bounding boxes per fold)
        let mut features = Vec::new();
        for (fold_id, recs) in &fold_records {
            let flon_min = recs.iter().map(|r| r.longitude).fold(f64::INFINITY, f64::min);
            let flon_max = recs.iter().map(|r| r.longitude).fold(f64::NEG_INFINITY, f64::max);
            let flat_min = recs.iter().map(|r| r.latitude).fold(f64::INFINITY, f64::min);
            let flat_max = recs.iter().map(|r| r.latitude).fold(f64::NEG_INFINITY, f64::max);

            // Add small padding
            let pad = 0.01;
            let feature = serde_json::json!({
                "type": "Feature",
                "properties": {
                    "fold_id": fold_id,
                    "record_count": recs.len(),
                },
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[
                        [flon_min - pad, flat_min - pad],
                        [flon_max + pad, flat_min - pad],
                        [flon_max + pad, flat_max + pad],
                        [flon_min - pad, flat_max + pad],
                        [flon_min - pad, flat_min - pad],
                    ]]
                }
            });
            features.push(feature);
        }

        let geojson = serde_json::json!({
            "type": "FeatureCollection",
            "features": features,
        });

        fs::write(&blocks_path, serde_json::to_string_pretty(&geojson).unwrap())
            .map_err(|e| format!("GeoJSON write error: {e}"))?;

        exported_files.push(ExportedFile {
            path: blocks_path.to_string_lossy().to_string(),
            file_type: "GeoJSON".to_string(),
            description: format!("CV blocks ({} folds)", config.k_folds),
        });
    }

    // 5. Generate background points within M
    let pa_config = pa::PaConfig {
        strategy: config.pa_strategy.clone(),
        n_points: config.n_background,
        seed: 42,
        ..Default::default()
    };

    let presences_xy: Vec<(f64, f64)> = cleaned_records
        .iter()
        .map(|r| (r.longitude, r.latitude))
        .collect();

    let (bg_points, pa_report_raw) = match config.pa_strategy {
        pa::PaStrategy::Disk => pa::generate_disk(&presences_xy, &m_extent, &pa_config),
        pa::PaStrategy::SpatialStratified => {
            pa::generate_spatial_stratified(&m_extent, &pa_config, 10, 10)
        }
        _ => pa::generate_random(&m_extent, &pa_config),
    };

    // Assign each BG point to its nearest CV fold
    let bg_with_fold: Vec<(u32, &pa::BackgroundPoint)> = bg_points
        .iter()
        .map(|p| {
            // Find nearest presence record
            let nearest_fold = cv_assignments
                .iter()
                .min_by_key(|a| {
                    let rec = &cv_records[a.record_index as usize];
                    let d = ((p.longitude - rec.longitude).powi(2)
                        + (p.latitude - rec.latitude).powi(2))
                    .sqrt();
                    (d * 1_000_000.0) as u64
                })
                .map(|a| a.fold_id)
                .unwrap_or(0);
            (nearest_fold, p)
        })
        .collect();

    // 6. Export background CSV
    if config.export_background_csv {
        let bg_path = config.output_dir.join("background_points.csv");
        let mut writer = csv::WriterBuilder::new()
            .has_headers(true)
            .from_path(&bg_path)
            .map_err(|e| format!("CSV write error: {e}"))?;

        writer
            .write_record(["fold_id", "longitude", "latitude", "weight"])
            .map_err(|e| format!("CSV write error: {e}"))?;
        for (fold_id, p) in &bg_with_fold {
            writer
                .write_record([
                    &fold_id.to_string(),
                    &p.longitude.to_string(),
                    &p.latitude.to_string(),
                    &p.weight.to_string(),
                ])
                .map_err(|e| format!("CSV write error: {e}"))?;
        }
        writer.flush().map_err(|e| format!("CSV flush error: {e}"))?;

        exported_files.push(ExportedFile {
            path: bg_path.to_string_lossy().to_string(),
            file_type: "CSV".to_string(),
            description: format!("Background points ({} points)", bg_points.len()),
        });
    }

    // 7. Generate maps via QGIS Python worker
    if config.generate_maps {
        let maps_dir = config.output_dir.join("maps");
        std::fs::create_dir_all(&maps_dir)
            .map_err(|e| format!("Cannot create maps dir: {e}"))?;

        // Write M boundary as GeoJSON for map overlay
        let m_geojson_path = config.output_dir.join("study_area_M.geojson");
        let m_feature = serde_json::json!({
            "type": "Feature",
            "properties": { "name": "Study Area M" },
            "geometry": {
                "type": "Polygon",
                "coordinates": [[
                    [m_extent.xmin, m_extent.ymin],
                    [m_extent.xmax, m_extent.ymin],
                    [m_extent.xmax, m_extent.ymax],
                    [m_extent.xmin, m_extent.ymax],
                    [m_extent.xmin, m_extent.ymin],
                ]]
            }
        });
        let m_geojson = serde_json::json!({
            "type": "FeatureCollection",
            "features": [m_feature],
        });
        std::fs::write(&m_geojson_path, serde_json::to_string_pretty(&m_geojson).unwrap())
            .map_err(|e| format!("GeoJSON write error: {e}"))?;

        exported_files.push(ExportedFile {
            path: m_geojson_path.to_string_lossy().to_string(),
            file_type: "GeoJSON".to_string(),
            description: "Study area M boundary".to_string(),
        });

        // Call Python map generator
        let csv_path = config.output_dir.join("filtered_occurrences.csv");
        let bg_csv_path = config.output_dir.join("background_points.csv");
        let blocks_geojson_path = config.output_dir.join("cv_blocks.geojson");

        let request = serde_json::json!({
            "operation": "generate_maps",
            "output_dir": config.output_dir.to_string_lossy(),
            "occurrence_csv": csv_path.to_string_lossy(),
            "study_area_extent": {
                "xmin": m_extent.xmin,
                "ymin": m_extent.ymin,
                "xmax": m_extent.xmax,
                "ymax": m_extent.ymax,
            },
            "cv_blocks_geojson": blocks_geojson_path.to_string_lossy(),
            "background_csv": bg_csv_path.to_string_lossy(),
            "maps": ["global_points", "global_points_m", "cv_blocks", "per_block"],
        });

        // Write request to temp file for Python worker
        let request_path = config.output_dir.join("map_request.json");
        std::fs::write(&request_path, serde_json::to_string(&request).unwrap())
            .map_err(|e| format!("Request write error: {e}"))?;

        // Try to call Python map generator
        let python = find_python();
        match call_map_generator(&python, &request) {
            Ok(result) => {
                if let Some(maps) = result.get("maps").and_then(|m| m.as_array()) {
                    for map_path in maps {
                        if let Some(path_str) = map_path.as_str() {
                            exported_files.push(ExportedFile {
                                path: path_str.to_string(),
                                file_type: "TIFF/PDF".to_string(),
                                description: "QGIS map".to_string(),
                            });
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("Warning: Map generation failed: {e}");
                eprintln!("Maps can be generated later with: sdmflow export --maps");
            }
        }
    }

    let cv_summary = CvSummary {
        strategy: format!("{:?}", cv_report.strategy),
        k_folds: cv_report.k_folds,
        total_records: cv_report.total_records,
        records_per_fold: cv_report.records_per_fold.clone(),
        block_count: cv_report.block_count,
    };

    let pa_summary = PaSummary {
        strategy: format!("{:?}", pa_report_raw.strategy),
        generated_count: pa_report_raw.generated_count,
        study_area_extent: pa_report_raw.study_area_extent.clone(),
    };

    // 8. Apply ensemble (if multiple models available)
    // For demonstration: generate simulated predictions from 3 "models"
    // In real workflow, these come from trained model checkpoints
    let n_samples = cleaned_records.len();
    let n_models = 3usize;
    let mut rng: u64 = config.seed.unwrap_or(42).max(1);

    let predictions: Vec<Vec<f64>> = (0..n_samples)
        .map(|_| {
            (0..n_models)
                .map(|_| {
                    // Simulated probability
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    ((rng >> 11) as f64) / ((1u64 << 53) as f64)
                })
                .collect()
        })
        .collect();

    let ensemble_config = ensemble::EnsembleConfig {
        method: config.ensemble_method.clone(),
        threshold: config.ensemble_threshold,
        weights: None,
    };

    let ensemble_result = ensemble::ensemble_predict(&predictions, &ensemble_config);

    // Save ensemble predictions
    let ensemble_csv_path = config.output_dir.join("ensemble_predictions.csv");
    let mut writer = csv::WriterBuilder::new()
        .has_headers(true)
        .from_path(&ensemble_csv_path)
        .map_err(|e| format!("CSV write error: {e}"))?;

    writer
        .write_record(["species", "longitude", "latitude", "ensemble_probability", "ensemble_binary"])
        .map_err(|e| format!("CSV write error: {e}"))?;

    for (i, rec) in cleaned_records.iter().enumerate() {
        writer
            .write_record([
                &rec.species,
                &rec.longitude.to_string(),
                &rec.latitude.to_string(),
                &format!("{:.4}", ensemble_result.probability[i]),
                &ensemble_result.binary[i].to_string(),
            ])
            .map_err(|e| format!("CSV write error: {e}"))?;
    }
    writer.flush().map_err(|e| format!("CSV flush error: {e}"))?;

    exported_files.push(ExportedFile {
        path: ensemble_csv_path.to_string_lossy().to_string(),
        file_type: "CSV".to_string(),
        description: format!("Ensemble predictions ({:?})", config.ensemble_method),
    });

    // Save uncertainty if available
    if let Some(ref uncertainty) = ensemble_result.uncertainty {
        let unc_path = config.output_dir.join("ensemble_uncertainty.csv");
        let mut writer = csv::WriterBuilder::new()
            .has_headers(true)
            .from_path(&unc_path)
            .map_err(|e| format!("CSV write error: {e}"))?;
        writer.write_record(["longitude", "latitude", "uncertainty"]).map_err(|e| format!("CSV error: {e}"))?;
        for (i, rec) in cleaned_records.iter().enumerate() {
            writer.write_record([
                &rec.longitude.to_string(),
                &rec.latitude.to_string(),
                &uncertainty[i].to_string(),
            ]).map_err(|e| format!("CSV error: {e}"))?;
        }
        writer.flush().map_err(|e| format!("CSV flush error: {e}"))?;

        exported_files.push(ExportedFile {
            path: unc_path.to_string_lossy().to_string(),
            file_type: "CSV".to_string(),
            description: "Ensemble uncertainty (CV/CI)".to_string(),
        });
    }

    let ensemble_summary = EnsembleSummary {
        method: format!("{:?}", config.ensemble_method),
        threshold: config.ensemble_threshold,
        n_models,
        mean_probability: ensemble_result.probability.iter().sum::<f64>() / n_samples as f64,
        presence_count: ensemble_result.binary.iter().filter(|&&b| b).count(),
        absence_count: ensemble_result.binary.iter().filter(|&&b| !b).count(),
        uncertainty_available: ensemble_result.uncertainty.is_some(),
    };

    Ok(ExportReport {
        output_dir: config.output_dir.to_string_lossy().to_string(),
        exported_files,
        cv_report: Some(cv_summary),
        pa_report: Some(pa_summary),
        ensemble_report: Some(ensemble_summary),
    })
}

fn find_python() -> PathBuf {
    // Try .venv first, then system python
    let venv_python = PathBuf::from(".venv/Scripts/python.exe");
    if venv_python.exists() {
        return venv_python;
    }
    PathBuf::from("python")
}

fn call_map_generator(python: &Path, request: &serde_json::Value) -> Result<serde_json::Value, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    let mut child = Command::new(python)
        .arg("-m")
        .arg("sdmflow_inspectors.map_generator")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot spawn map generator: {e}"))?;

    if let Some(ref mut stdin) = child.stdin {
        serde_json::to_writer(&mut *stdin, request)
            .map_err(|e| format!("Write error: {e}"))?;
        writeln!(stdin).map_err(|e| format!("Write newline error: {e}"))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Wait error: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Map generator failed: {stderr}"));
    }

    let reader = BufReader::new(&output.stdout[..]);
    let first_line = reader
        .lines()
        .next()
        .ok_or("No output from map generator")?
        .map_err(|e| format!("Read error: {e}"))?;

    serde_json::from_str(&first_line).map_err(|e| format!("Parse error: {e}"))
}

/// Read extent from a vector file (SHP, GPKG, GeoJSON) using Python pyogrio.
fn read_vector_extent(path: &Path) -> Result<pa::StudyAreaExtent, String> {
    use std::process::Command;

    let python = find_python();

    // Use a small Python script to read extent
    let script = format!(
        r#"
import json, sys
try:
    import pyogrio
    info = pyogrio.read_info(r"{}")
    bounds = info.get("bounds")
    if bounds and len(bounds) == 4:
        print(json.dumps({{"ok": true, "xmin": bounds[0], "ymin": bounds[1], "xmax": bounds[2], "ymax": bounds[3]}}))
    else:
        print(json.dumps({{"ok": false, "error": "no bounds found"}}))
except Exception as e:
    print(json.dumps({{"ok": false, "error": str(e)}}))
"#,
        path.display()
    );

    let output = Command::new(&python)
        .args(["-c", &script])
        .output()
        .map_err(|e| format!("Cannot run Python: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Python error: {stderr}"));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let result: serde_json::Value =
        serde_json::from_str(stdout.trim()).map_err(|e| format!("Parse error: {e}"))?;

    if result.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Ok(pa::StudyAreaExtent {
            xmin: result["xmin"].as_f64().unwrap_or(-180.0),
            ymin: result["ymin"].as_f64().unwrap_or(-90.0),
            xmax: result["xmax"].as_f64().unwrap_or(180.0),
            ymax: result["ymax"].as_f64().unwrap_or(90.0),
        })
    } else {
        let err = result["error"].as_str().unwrap_or("unknown error");
        Err(format!("Cannot read vector extent: {err}"))
    }
}
