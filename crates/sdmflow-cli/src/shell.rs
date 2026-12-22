//! Conversational CLI shell: interactive REPL for sdmflow workflow.
//!
//! Commands:
//!   /doctor        — Check environment
//!   /import        — Import data sources
//!   /clean         — Clean occurrence data
//!   /cv            — Configure CV/PA
//!   /status        — Show workflow progress
//!   /seed          — Set global random seed
//!   /help          — Show available commands
//!   /quit          — Exit
//!
//! Natural language examples:
//!   "import data from E:\data"          → /import
//!   "clean the occurrence data"         → /clean
//!   "show me the current progress"      → /status

#![allow(dead_code, unused_variables)]

use crate::workflow::{self, WorkflowState};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Shell configuration.
pub struct ShellConfig {
    pub project_dir: PathBuf,
    pub species: String,
    pub python: PathBuf,
    pub verbose: bool,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            project_dir: PathBuf::from("."),
            species: "Unknown species".to_string(),
            python: PathBuf::from("python"),
            verbose: false,
        }
    }
}

/// Shell execution result.
pub enum ShellResult {
    Continue,
    Quit,
    Error(String),
}

/// Run the interactive shell.
pub fn run_shell(config: &ShellConfig) {
    println!("╔══════════════════════════════════════════════════════════╗");
    println!("║              sdmflow — Species Distribution Modeling     ║");
    println!("║                     Interactive Workflow                 ║");
    println!("╚══════════════════════════════════════════════════════════╝");
    println!();
    println!("Type /help for available commands, or describe what you want to do.");
    println!("Type /quit to exit.\n");

    let state_path = config.project_dir.join("workflow_state.yaml");
    let mut state = match std::fs::read_to_string(&state_path) {
        Ok(raw) => match serde_yaml::from_str::<WorkflowState>(&raw) {
            Ok(s) if s.model.is_none() && s.projection.is_none() => s,
            _ => {
                eprintln!("error[SDMFLOW_UNVERIFIED_STATE]: {}", state_path.display());
                return;
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => WorkflowState::new(&config.species),
        Err(e) => {
            eprintln!("error[SDMFLOW_STATE_READ]: {e}");
            return;
        }
    };
    workflow::print_progress(&state);
    println!();

    loop {
        let stage_str = format!("{:?}", state.current_stage);
        print!("sdmflow [{}] > ", stage_str.to_lowercase());
        io::stdout().flush().ok();

        let mut input = String::new();
        if !matches!(io::stdin().read_line(&mut input), Ok(n) if n > 0) {
            break;
        }
        let input = input.trim();

        if input.is_empty() {
            continue;
        }

        let result = if input.starts_with('/') {
            handle_command(input, &mut state, config)
        } else {
            handle_natural_language(input, &mut state, config)
        };

        match result {
            ShellResult::Continue => {}
            ShellResult::Quit => {
                println!("Saving workflow state...");
                if let Err(e) = state.save(&config.project_dir) {
                    eprintln!("Warning: {}", e);
                }
                println!("Goodbye.");
                break;
            }
            ShellResult::Error(msg) => {
                eprintln!("Error: {}", msg);
                continue;
            }
        }

        // Auto-save after each command
        let _ = state.save(&config.project_dir);
    }
}

/// Handle slash commands.
fn handle_command(input: &str, state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    let parts: Vec<&str> = input.splitn(2, ' ').collect();
    let cmd = parts[0].to_lowercase();
    let args = parts.get(1).map(|s| s.trim()).unwrap_or("");

    match cmd.as_str() {
        "/help" | "/h" | "/?" => {
            show_help();
            ShellResult::Continue
        }

        "/quit" | "/exit" | "/q" => ShellResult::Quit,

        "/status" | "/s" => {
            workflow::print_progress(state);
            ShellResult::Continue
        }

        "/seed" => {
            state.prompt_seed();
            ShellResult::Continue
        }

        "/doctor" | "/d" => {
            println!("Running environment check...\n");
            let system = crate::doctor::detect_system();
            let tools = crate::tools::detect_tools();
            let guard_config = crate::guard::GuardConfig::default();
            let guard_report = crate::guard::check_resources(&system, &guard_config);

            println!(
                "CPU: {} cores — {}",
                system.cpu.logical_cores, system.cpu.model
            );
            println!(
                "RAM: {:.1} GB total, {:.1} GB available",
                system.memory.total_bytes as f64 / 1e9,
                system.memory.available_bytes as f64 / 1e9
            );
            println!(
                "GPU: {}",
                if system.gpus.is_empty() {
                    "None".to_string()
                } else {
                    format!(
                        "{} ({})",
                        system.gpus[0].device_name, system.gpus[0].backend
                    )
                }
            );
            if let Some(ref java) = tools.java {
                println!("Java: {} (major {})", java.version, java.major_version);
            } else {
                println!("Java: Not found");
            }
            if let Some(ref python) = tools.python {
                println!("Python: {}", python.version);
            }
            if let Some(ref gdal) = tools.gdal {
                println!("GDAL: {}", gdal.version);
            }
            println!(
                "\nGuard: {}",
                if guard_report.safe_to_proceed {
                    "✓ Safe"
                } else {
                    "✗ Issues detected"
                }
            );
            ShellResult::Continue
        }

        "/import" | "/i" => {
            if args.is_empty() {
                print!("Enter paths (semicolon-separated): ");
                io::stdout().flush().ok();
                let mut paths_input = String::new();
                io::stdin().read_line(&mut paths_input).ok();
                let paths = paths_input.trim();
                if paths.is_empty() {
                    return ShellResult::Error("No paths provided.".to_string());
                }
                execute_import(paths, state, config)
            } else {
                execute_import(args, state, config)
            }
        }

        "/clean" | "/c" => execute_clean(state, config),

        "/cv" => execute_cv_config(state, config),

        "/train" | "/t" | "/tune" | "/ensemble" | "/e" | "/project" | "/p" | "/export"
        | "/report" | "/r" => unavailable(),
        _ => {
            // Try natural language fallback
            handle_natural_language(input, state, config)
        }
    }
}

/// Handle natural language input.
fn handle_natural_language(
    input: &str,
    state: &mut WorkflowState,
    config: &ShellConfig,
) -> ShellResult {
    let lower = input.to_lowercase();

    // Import
    if lower.contains("import") || lower.contains("load") || lower.contains("scan") {
        if let Some(path) = extract_path(&lower) {
            return execute_import(&path, state, config);
        }
        return execute_import("", state, config);
    }

    // Clean
    if lower.contains("clean") || lower.contains("filter") || lower.contains("deduplicate") {
        return execute_clean(state, config);
    }

    // CV
    if lower.contains("cross")
        || lower.contains("cv")
        || lower.contains("fold")
        || lower.contains("cluster")
    {
        return execute_cv_config(state, config);
    }

    if [
        "train",
        "fit",
        "model",
        "tune",
        "hyperparameter",
        "optimize",
        "ensemble",
        "combine",
        "average",
        "project",
        "predict",
        "map",
        "export",
        "save",
        "download",
        "report",
        "summary",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        return unavailable();
    }

    // Status
    if lower.contains("status") || lower.contains("progress") || lower.contains("where") {
        workflow::print_progress(state);
        return ShellResult::Continue;
    }

    // Doctor
    if lower.contains("doctor") || lower.contains("check") || lower.contains("environment") {
        return handle_command("/doctor", state, config);
    }

    // Help
    if lower.contains("help") || lower.contains("what") || lower.contains("how") {
        show_help();
        return ShellResult::Continue;
    }

    ShellResult::Error(format!(
        "I didn't understand '{}'. Try /help or describe what you want to do.",
        input
    ))
}

// ── Command implementations ───────────────────────────────────────────────────

fn execute_import(paths: &str, state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    if paths.is_empty() {
        return ShellResult::Error("No paths provided. Usage: /import <path1;path2>".to_string());
    }

    let parsed = crate::scanner::parse_input_paths(paths);
    if parsed.is_empty() {
        return ShellResult::Error("No valid paths found.".to_string());
    }

    // Prompt for seed if not set
    if state.global_seed == 42 {
        state.prompt_seed();
    }

    println!("Scanning {} paths...", parsed.len());
    let discovered = crate::scanner::discover_files(&parsed, true);

    let total = discovered.len();
    let files = discovered
        .iter()
        .filter(|d| d.source_type == crate::manifest::SourceType::File)
        .count();
    let dirs = discovered
        .iter()
        .filter(|d| d.source_type == crate::manifest::SourceType::Directory)
        .count();

    println!("Found: {} files, {} directories", files, dirs);

    // Show role breakdown
    let mut role_counts = std::collections::HashMap::new();
    for d in &discovered {
        *role_counts.entry(format!("{:?}", d.role)).or_insert(0) += 1;
    }
    for (role, count) in &role_counts {
        println!("  {}: {}", role, count);
    }

    // Update workflow state
    workflow::update_after_import(
        state,
        &parsed.join(";"),
        files as u64,
        "EPSG:4326",
        "manifest.yaml",
    );

    println!("\n✓ Import complete. Run /clean next.");
    ShellResult::Continue
}

fn execute_clean(state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    let occ = match &state.occurrence {
        Some(o) => o,
        None => return ShellResult::Error("No data imported yet. Run /import first.".to_string()),
    };

    if let Some(ref csv_path) = occ.cleaned_csv_path {
        println!("Already cleaned: {}", csv_path);
        print!("Re-clean? [y/N]: ");
        io::stdout().flush().ok();
        let mut input = String::new();
        io::stdin().read_line(&mut input).ok();
        if !input.trim().to_lowercase().starts_with('y') {
            return ShellResult::Continue;
        }
    }

    // Get CSV path from import
    let source_path = &occ.source_path;
    let csv_path = if Path::new(source_path).exists() {
        source_path.clone()
    } else {
        print!("Enter occurrence CSV path: ");
        io::stdout().flush().ok();
        let mut input = String::new();
        io::stdin().read_line(&mut input).ok();
        input.trim().to_string()
    };

    if csv_path.is_empty() {
        return ShellResult::Error("No CSV path provided.".to_string());
    }

    // Load and clean
    let records = match load_csv(&csv_path) {
        Ok(r) => r,
        Err(e) => return ShellResult::Error(e),
    };

    println!("Loaded {} records from {}", records.len(), csv_path);

    let config_clean = crate::cleaning::CleaningConfig {
        remove_duplicates: true,
        ..Default::default()
    };
    let (report, cleaned) = crate::cleaning::clean_occurrences(&records, &config_clean);

    println!(
        "Cleaning: {} valid, {} removed ({} duplicates)",
        report.valid_records, report.removed_records, report.duplicates_removed
    );

    // Ask about thinning
    print!("Apply thinning? (km, or 0 to skip) [10]: ");
    io::stdout().flush().ok();
    let mut thin_input = String::new();
    io::stdin().read_line(&mut thin_input).ok();
    let thin_km: f64 = thin_input.trim().parse().unwrap_or(10.0);

    let (final_records, thin_strategy, thin_dist) = if thin_km > 0.0 {
        let thin_records: Vec<crate::thinning::ThinRecord> = cleaned
            .iter()
            .map(|r| crate::thinning::ThinRecord {
                row_index: r.row_index,
                longitude: r.longitude,
                latitude: r.latitude,
            })
            .collect();
        let (kept, thin_report) = crate::thinning::thin_distance(&thin_records, thin_km);
        let final_recs: Vec<crate::cleaning::OccurrenceRecord> =
            kept.iter().map(|&i| cleaned[i].clone()).collect();
        println!(
            "Thinning ({} km): {} -> {} records",
            thin_km, thin_report.input_count, thin_report.output_count
        );
        (final_recs, Some("DistanceBased".to_string()), Some(thin_km))
    } else {
        (cleaned, None, None)
    };

    // Update workflow
    workflow::update_after_clean(
        state,
        report.valid_records,
        Some(final_records.len() as u64),
        thin_strategy,
        thin_dist,
        report
            .issues
            .iter()
            .map(|i| format!("[{}] {}", i.code, i.message))
            .collect(),
        "cleaned.csv",
    );

    println!("\n✓ Clean complete. Run /cv to configure cross-validation.");
    ShellResult::Continue
}

fn execute_cv_config(state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    println!("\n=== Cross-Validation Configuration ===\n");

    // CV strategy
    println!("CV strategies:");
    println!("  1. Cluster Spatial (default, blockCV cv_cluster)");
    println!("  2. Cluster Environmental");
    println!("  3. Spatial Block (blockCV cv_spatial)");
    println!("  4. Random K-fold");
    println!("  5. Buffer LOO");
    print!("Select [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let cv_strategy = match input.trim() {
        "2" => "ClusterEnvironmental",
        "3" => "SpatialBlock",
        "4" => "RandomKFold",
        "5" => "BufferLOO",
        _ => "ClusterSpatial",
    };

    // K folds
    print!("Number of folds [5]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let k_folds: u32 = input.trim().parse().unwrap_or(5);

    // PA strategy
    println!("\nBackground sampling:");
    println!("  1. Random (default)");
    println!("  2. Disk (buffer around presences)");
    println!("  3. Spatial Stratified");
    print!("Select [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let pa_strategy = match input.trim() {
        "2" => "Disk",
        "3" => "SpatialStratified",
        _ => "Random",
    };

    print!("Number of background points [10000]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let n_bg: u64 = input.trim().parse().unwrap_or(10000);

    workflow::update_after_cv(
        state,
        cv_strategy,
        k_folds,
        Some(200000.0),
        None,
        pa_strategy,
        n_bg,
        "auto_buffer",
        Some(0.5),
        None,
        None,
        None,
    );

    println!(
        "\n✓ CV configured: {} strategy, {} folds, {} {} background points",
        cv_strategy, k_folds, n_bg, pa_strategy
    );
    println!("Design recorded only. No models trained.");
    ShellResult::Continue
}

fn unavailable() -> ShellResult {
    ShellResult::Error(
        "SDMFLOW_UNAVAILABLE: no validated model pipeline in the legacy shell".into(),
    )
}

// ── Helpers ────────────────────────────────────────────────────────────────────

fn show_help() {
    println!("\n╔══════════════════════════════════════════════════════════╗");
    println!("║                    Available Commands                    ║");
    println!("╠══════════════════════════════════════════════════════════╣");
    println!("║ /doctor        Check environment & resources            ║");
    println!("║ /import        Import data sources                      ║");
    println!("║ /clean         Clean occurrence data                    ║");
    println!("║ /cv            Configure cross-validation & PA          ║");
    println!("║ /status        Show workflow progress                   ║");
    println!("║ /seed          Set global random seed                   ║");
    println!("║ /help          Show this help                           ║");
    println!("║ /quit          Exit sdmflow                             ║");
    println!("╠══════════════════════════════════════════════════════════╣");
    println!("║ Natural language also works:                            ║");
    println!("║   \"import data from E:\\data\"                           ║");
    println!("╚══════════════════════════════════════════════════════════╝\n");
}

fn extract_path(input: &str) -> Option<String> {
    // Look for path-like patterns
    for word in input.split_whitespace() {
        if word.contains(':') || word.contains('/') || word.contains('\\') {
            return Some(word.trim_matches(|c| c == '"' || c == '\'').to_string());
        }
    }
    None
}

fn extract_model_name(input: &str) -> Option<String> {
    let lower = input.to_lowercase();
    if lower.contains("glm") {
        return Some("GLM".to_string());
    }
    if lower.contains("cta") || lower.contains("tree") {
        return Some("CTA".to_string());
    }
    if lower.contains("rf") || lower.contains("random forest") {
        return Some("RF".to_string());
    }
    if lower.contains("xgb") || lower.contains("boost") {
        return Some("XGBoost".to_string());
    }
    if lower.contains("ann") || lower.contains("neural") || lower.contains("dnn") {
        return Some("ANN".to_string());
    }
    if lower.contains("maxent") || lower.contains("entropy") {
        return Some("MAXENT".to_string());
    }
    None
}

fn load_csv(path: &str) -> Result<Vec<crate::cleaning::OccurrenceRecord>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Cannot open CSV: {e}"))?;
    let reader = std::io::BufReader::new(file);
    let mut csv_reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(reader);

    let headers = csv_reader
        .headers()
        .map_err(|e| format!("Cannot read headers: {e}"))?
        .clone();
    let headers_lower: Vec<String> = headers.iter().map(|h| h.to_lowercase()).collect();

    let sp_col = headers_lower
        .iter()
        .position(|h| h.contains("species") || h.contains("sp"));
    let lon_col = headers_lower
        .iter()
        .position(|h| h == "lon" || h == "longitude" || h == "decimal_longitude" || h == "x");
    let lat_col = headers_lower
        .iter()
        .position(|h| h == "lat" || h == "latitude" || h == "decimal_latitude" || h == "y");

    let sp_idx = sp_col.ok_or("Cannot detect species column")?;
    let lon_idx = lon_col.ok_or("Cannot detect longitude column")?;
    let lat_idx = lat_col.ok_or("Cannot detect latitude column")?;

    let mut records = Vec::new();
    for (i, result) in csv_reader.records().enumerate() {
        let record = match result {
            Ok(r) => r,
            Err(_) => continue,
        };
        let lon: f64 = match record.get(lon_idx).and_then(|s| s.parse().ok()) {
            Some(v) => v,
            None => continue,
        };
        let lat: f64 = match record.get(lat_idx).and_then(|s| s.parse().ok()) {
            Some(v) => v,
            None => continue,
        };
        let sp = record.get(sp_idx).unwrap_or("").to_string();
        records.push(crate::cleaning::OccurrenceRecord {
            row_index: i as u64,
            species: sp,
            longitude: lon,
            latitude: lat,
            extra: None,
        });
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_model_name() {
        assert_eq!(
            extract_model_name("train a random forest"),
            Some("RF".to_string())
        );
        assert_eq!(
            extract_model_name("I want to use XGBoost"),
            Some("XGBoost".to_string())
        );
        assert_eq!(
            extract_model_name("neural network model"),
            Some("ANN".to_string())
        );
        assert_eq!(
            extract_model_name("maxent entropy"),
            Some("MAXENT".to_string())
        );
        assert_eq!(extract_model_name("logistic regression"), None); // "glm" not in phrase
    }

    #[test]
    fn test_extract_path() {
        assert_eq!(
            extract_path("import data from E:\\data"),
            Some("E:\\data".to_string())
        );
        assert_eq!(
            extract_path("load C:/files/test.csv"),
            Some("C:/files/test.csv".to_string())
        );
        assert_eq!(extract_path("no path here"), None);
    }

    #[test]
    fn test_natural_language_import() {
        // Just verify it doesn't panic
        let _ = extract_path("import from E:\\SDM_data\\Tuta_absoluta");
    }
}

#[test]
fn no_fake_models() {
    let mut state = WorkflowState::new("a");
    workflow::update_after_cv(
        &mut state, "random", 3, None, None, "random", 6, "box", None, None, None, None,
    );
    let cfg = ShellConfig::default();
    for input in [
        "/train GLM",
        "/project",
        "/tune RF",
        "/ensemble",
        "/export",
        "/report",
        "train a model",
    ] {
        assert!(matches!(
            handle_command(input, &mut state, &cfg),
            ShellResult::Error(_)
        ));
        assert!(state.model.is_none());
    }
}
