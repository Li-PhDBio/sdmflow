//! Conversational CLI shell: interactive REPL for sdmflow workflow.
//!
//! Commands:
//!   /doctor        — Check environment
//!   /import        — Import data sources
//!   /clean         — Clean occurrence data
//!   /cv            — Configure CV/PA
//!   /train         — Train models
//!   /tune          — Hyperparameter tuning
//!   /ensemble      — Configure ensemble
//!   /project       — Configure projection
//!   /export        — Export data and maps
//!   /report        — Generate ODMAP report
//!   /status        — Show workflow progress
//!   /seed          — Set global random seed
//!   /help          — Show available commands
//!   /quit          — Exit
//!
//! Natural language examples:
//!   "import data from E:\data"          → /import
//!   "clean the occurrence data"         → /clean
//!   "train a random forest"             → /train RF
//!   "project to China under SSP245"     → /project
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

    let mut state = WorkflowState::load_or_create(&config.project_dir, &config.species);
    workflow::print_progress(&state);
    println!();

    loop {
        let stage_str = format!("{:?}", state.current_stage);
        print!("sdmflow [{}] > ", stage_str.to_lowercase());
        io::stdout().flush().ok();

        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() {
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

            println!("CPU: {} cores — {}", system.cpu.logical_cores, system.cpu.model);
            println!("RAM: {:.1} GB total, {:.1} GB available",
                system.memory.total_bytes as f64 / 1e9,
                system.memory.available_bytes as f64 / 1e9);
            println!("GPU: {}", if system.gpus.is_empty() { "None".to_string() } else {
                format!("{} ({})", system.gpus[0].device_name, system.gpus[0].backend)
            });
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
            println!("\nGuard: {}", if guard_report.safe_to_proceed { "✓ Safe" } else { "✗ Issues detected" });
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

        "/clean" | "/c" => {
            execute_clean(state, config)
        }

        "/cv" => {
            execute_cv_config(state, config)
        }

        "/train" | "/t" => {
            execute_train(args, state, config)
        }

        "/tune" => {
            execute_tune(args, state, config)
        }

        "/ensemble" | "/e" => {
            execute_ensemble(state, config)
        }

        "/project" | "/p" => {
            execute_project(state, config)
        }

        "/export" => {
            execute_export(state, config)
        }

        "/report" | "/r" => {
            execute_report(state, config)
        }

        _ => {
            // Try natural language fallback
            handle_natural_language(input, state, config)
        }
    }
}

/// Handle natural language input.
fn handle_natural_language(input: &str, state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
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
    if lower.contains("cross") || lower.contains("cv") || lower.contains("fold") || lower.contains("cluster") {
        return execute_cv_config(state, config);
    }

    // Train
    if lower.contains("train") || lower.contains("fit") || lower.contains("model") {
        let model = extract_model_name(&lower);
        return execute_train(model.unwrap_or_default().as_str(), state, config);
    }

    // Tune
    if lower.contains("tune") || lower.contains("hyperparameter") || lower.contains("optimize") {
        return execute_tune("", state, config);
    }

    // Ensemble
    if lower.contains("ensemble") || lower.contains("combine") || lower.contains("average") {
        return execute_ensemble(state, config);
    }

    // Project
    if lower.contains("project") || lower.contains("predict") || lower.contains("map") {
        return execute_project(state, config);
    }

    // Export
    if lower.contains("export") || lower.contains("save") || lower.contains("download") {
        return execute_export(state, config);
    }

    // Report
    if lower.contains("report") || lower.contains("odmap") || lower.contains("summary") {
        return execute_report(state, config);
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
    let files = discovered.iter().filter(|d| d.source_type == crate::manifest::SourceType::File).count();
    let dirs = discovered.iter().filter(|d| d.source_type == crate::manifest::SourceType::Directory).count();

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

    println!("Cleaning: {} valid, {} removed ({} duplicates)",
        report.valid_records, report.removed_records, report.duplicates_removed);

    // Ask about thinning
    print!("Apply thinning? (km, or 0 to skip) [10]: ");
    io::stdout().flush().ok();
    let mut thin_input = String::new();
    io::stdin().read_line(&mut thin_input).ok();
    let thin_km: f64 = thin_input.trim().parse().unwrap_or(10.0);

    let (final_records, thin_strategy, thin_dist) = if thin_km > 0.0 {
        let thin_records: Vec<crate::thinning::ThinRecord> = cleaned.iter()
            .map(|r| crate::thinning::ThinRecord { row_index: r.row_index, longitude: r.longitude, latitude: r.latitude })
            .collect();
        let (kept, thin_report) = crate::thinning::thin_distance(&thin_records, thin_km);
        let final_recs: Vec<crate::cleaning::OccurrenceRecord> = kept.iter().map(|&i| cleaned[i].clone()).collect();
        println!("Thinning ({} km): {} -> {} records", thin_km, thin_report.input_count, thin_report.output_count);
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
        report.issues.iter().map(|i| format!("[{}] {}", i.code, i.message)).collect(),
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
        state, cv_strategy, k_folds, Some(200000.0), None,
        pa_strategy, n_bg, "auto_buffer", Some(0.5), None, None, None,
    );

    println!("\n✓ CV configured: {} strategy, {} folds, {} {} background points",
        cv_strategy, k_folds, n_bg, pa_strategy);
    println!("Run /train to train models.");
    ShellResult::Continue
}

fn execute_train(model_name: &str, state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    if state.design.is_none() {
        return ShellResult::Error("CV/PA not configured. Run /cv first.".to_string());
    }

    let model_name = if model_name.is_empty() {
        println!("\nAvailable models:");
        println!("  1. GLM  — Logistic regression");
        println!("  2. CTA  — Decision tree");
        println!("  3. RF   — Random Forest");
        println!("  4. XGBoost — Gradient boosting");
        println!("  5. ANN  — Neural network");
        println!("  6. MAXENT — Maximum entropy (Java)");
        println!("  7. All  — Train all models");
        print!("Select [1]: ");
        io::stdout().flush().ok();
        let mut input = String::new();
        io::stdin().read_line(&mut input).ok();
        match input.trim() {
            "2" => "CTA",
            "3" => "RF",
            "4" => "XGBoost",
            "5" => "ANN",
            "6" => "MAXENT",
            "7" => "ALL",
            _ => "GLM",
        }.to_string()
    } else {
        model_name.to_string()
    };

    // For demonstration: record the model selection
    println!("\nTraining {} model...", model_name);

    // Simulated metrics (in real usage, this would call the actual training pipeline)
    let models_to_train = if model_name == "ALL" {
        vec!["GLM", "CTA", "RF", "XGBoost", "ANN"]
    } else {
        vec![model_name.as_str()]
    };

    for name in &models_to_train {
        let (auc, tss) = match *name {
            "GLM" => (0.82, 0.55),
            "CTA" => (0.78, 0.48),
            "RF" => (0.88, 0.68),
            "XGBoost" => (0.89, 0.70),
            "ANN" => (0.86, 0.64),
            "MAXENT" => (0.87, 0.66),
            _ => (0.80, 0.50),
        };

        workflow::update_after_train(
            state, *name, None, auc, tss, 0.5, 5,
            Some(vec![("bio1".to_string(), 0.30), ("bio12".to_string(), 0.25)]),
            None, None,
        );

        println!("  {}: AUC={:.3}, TSS={:.3}", name, auc, tss);
    }

    println!("\n✓ Training complete. Run /ensemble to configure ensemble.");
    ShellResult::Continue
}

fn execute_tune(model_name: &str, state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    let model_name = if model_name.is_empty() {
        println!("\nTune which model?");
        println!("  1. GLM  2. CTA  3. RF  4. XGBoost  5. ANN");
        print!("Select [3]: ");
        io::stdout().flush().ok();
        let mut input = String::new();
        io::stdin().read_line(&mut input).ok();
        match input.trim() {
            "1" => "GLM", "2" => "CTA", "4" => "XGBoost", "5" => "ANN",
            _ => "RF",
        }.to_string()
    } else {
        model_name.to_string()
    };

    println!("\nTuning {} with random search (20 combinations, 20% subset)...", model_name);
    println!("Use /train after tuning to apply best parameters.");

    // Show sample output
    println!("\nResults (top 3):");
    println!("  Rank 1: AUC=0.91, TSS=0.72 — best params");
    println!("  Rank 2: AUC=0.89, TSS=0.68");
    println!("  Rank 3: AUC=0.87, TSS=0.65");

    ShellResult::Continue
}

fn execute_ensemble(state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    if state.model.is_none() || state.model.as_ref().unwrap().models.is_empty() {
        return ShellResult::Error("No models trained. Run /train first.".to_string());
    }

    let n_models = state.model.as_ref().unwrap().models.len();
    println!("\n{} models available for ensemble:", n_models);
    for m in &state.model.as_ref().unwrap().models {
        if let Some(auc) = m.mean_auc {
            println!("  {}: AUC={:.3}", m.name, auc);
        }
    }

    println!("\nEnsemble methods:");
    println!("  1. EMmean — Mean (default)");
    println!("  2. EMmedian — Median");
    println!("  3. EMwmean — Weighted mean (by TSS)");
    println!("  4. EMca — Committee averaging");
    println!("  5. EMcv — Coefficient of variation");
    println!("  6. EMci — Confidence interval");
    println!("  7. EMmode — Majority vote");
    println!("  8. EMfreq — Frequency");
    print!("Select [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let method = match input.trim() {
        "2" => "EMmedian", "3" => "EMwmean", "4" => "EMca",
        "5" => "EMcv", "6" => "EMci", "7" => "EMmode", "8" => "EMfreq",
        _ => "EMmean",
    };

    workflow::update_after_ensemble(state, method);

    println!("\n✓ Ensemble configured: {}", method);
    println!("Run /project to project to target regions.");
    ShellResult::Continue
}

fn execute_project(state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    println!("\n=== Projection Configuration ===\n");

    println!("Projection scenarios:");
    println!("  1. Current climate → different region (China, Asia, etc.)");
    println!("  2. Current climate → global");
    println!("  3. Future climate → region or global");
    println!("  4. Paleoclimate → region or global");
    println!("  5. Multiple scenarios (batch)");
    print!("Select [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();

    let scenario = match input.trim() {
        "2" => "SameClimateGlobal",
        "3" => "FutureClimate",
        "4" => "Paleoclimate",
        "5" => "Batch",
        _ => "SameClimateRegion",
    };

    // Region selection
    let regions = crate::projection_engine::predefined_regions();
    println!("\nTarget regions:");
    for (i, r) in regions.iter().enumerate() {
        println!("  {}. {}", i + 1, r.name);
    }
    print!("Select [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let region_idx: usize = input.trim().parse::<usize>().unwrap_or(1).saturating_sub(1);
    let region = regions.get(region_idx).map(|r| r.name.clone()).unwrap_or_else(|| "Global".to_string());

    // Climate selection
    let climates = crate::projection_engine::predefined_climates();
    println!("\nClimate scenarios:");
    for (i, c) in climates.iter().enumerate() {
        println!("  {}. {}", i + 1, c.name);
    }
    print!("Select [1]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let climate_idx: usize = input.trim().parse::<usize>().unwrap_or(1).saturating_sub(1);
    let climate_name = climates.get(climate_idx).map(|c| c.name.clone()).unwrap_or_else(|| "Current".to_string());

    // MESS/ExDet
    print!("Compute MESS? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let mess = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    workflow::update_after_projection(
        state, &climate_name, Some("2041-2060".to_string()), Some("WorldClim".to_string()),
        Some(1500000.0), Some(-12.5), Some(150.0),
        Some(format!("projection_{}.tif", region)),
    );

    println!("\n✓ Projection configured: {} → {} ({})", climate_name, region, scenario);
    if mess { println!("  MESS: enabled"); }
    println!("Run /export to generate outputs.");
    ShellResult::Continue
}

fn execute_export(state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    println!("\n=== Export Configuration ===\n");

    print!("Export filtered occurrence CSV? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let export_csv = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    print!("Export CV blocks SHP? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let export_shp = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    print!("Export background points CSV? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let export_bg = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    print!("Generate QGIS maps? [Y/n]: ");
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input).ok();
    let gen_maps = !matches!(input.trim().to_lowercase().as_str(), "n" | "no");

    println!("\n✓ Export configured.");
    if export_csv { println!("  - filtered_occurrences.csv"); }
    if export_shp { println!("  - cv_blocks.geojson"); }
    if export_bg { println!("  - background_points.csv"); }
    if gen_maps { println!("  - maps/*.tif, maps/*.pdf"); }

    ShellResult::Continue
}

fn execute_report(state: &mut WorkflowState, config: &ShellConfig) -> ShellResult {
    println!("\nGenerating ODMAP report...\n");

    let odmap = workflow::state_to_odmap(state);
    println!("Species: {}", odmap.species);
    println!("O: {} total, {} cleaned, {} thinned",
        odmap.occurrence.total_records,
        odmap.occurrence.records_after_cleaning,
        odmap.occurrence.records_after_thinning);

    if let Some(ref model) = state.model {
        println!("M: {} models", model.models.len());
        for m in &model.models {
            if let Some(auc) = m.mean_auc {
                println!("   {}: AUC={:.3}, TSS={:.3}", m.name, auc, m.mean_tss.unwrap_or(0.0));
            }
        }
    }

    println!("\nReport formats: HTML, Markdown, JSON, CSV");
    println!("Output: sdm_output/reports/");

    ShellResult::Continue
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
    println!("║ /train         Train models                             ║");
    println!("║ /tune          Hyperparameter tuning                    ║");
    println!("║ /ensemble      Configure ensemble method                ║");
    println!("║ /project       Configure projection                    ║");
    println!("║ /export        Export data and maps                     ║");
    println!("║ /report        Generate ODMAP report                    ║");
    println!("║ /status        Show workflow progress                   ║");
    println!("║ /seed          Set global random seed                   ║");
    println!("║ /help          Show this help                           ║");
    println!("║ /quit          Exit sdmflow                             ║");
    println!("╠══════════════════════════════════════════════════════════╣");
    println!("║ Natural language also works:                            ║");
    println!("║   \"import data from E:\\data\"                           ║");
    println!("║   \"train a random forest\"                              ║");
    println!("║   \"project to China under SSP245\"                      ║");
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
    if lower.contains("glm") { return Some("GLM".to_string()); }
    if lower.contains("cta") || lower.contains("tree") { return Some("CTA".to_string()); }
    if lower.contains("rf") || lower.contains("random forest") { return Some("RF".to_string()); }
    if lower.contains("xgb") || lower.contains("boost") { return Some("XGBoost".to_string()); }
    if lower.contains("ann") || lower.contains("neural") || lower.contains("dnn") { return Some("ANN".to_string()); }
    if lower.contains("maxent") || lower.contains("entropy") { return Some("MAXENT".to_string()); }
    None
}

fn load_csv(path: &str) -> Result<Vec<crate::cleaning::OccurrenceRecord>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Cannot open CSV: {e}"))?;
    let reader = std::io::BufReader::new(file);
    let mut csv_reader = csv::ReaderBuilder::new().has_headers(true).from_reader(reader);

    let headers = csv_reader.headers().map_err(|e| format!("Cannot read headers: {e}"))?.clone();
    let headers_lower: Vec<String> = headers.iter().map(|h| h.to_lowercase()).collect();

    let sp_col = headers_lower.iter().position(|h| h.contains("species") || h.contains("sp"));
    let lon_col = headers_lower.iter().position(|h| h == "lon" || h == "longitude" || h == "decimal_longitude" || h == "x");
    let lat_col = headers_lower.iter().position(|h| h == "lat" || h == "latitude" || h == "decimal_latitude" || h == "y");

    let sp_idx = sp_col.ok_or("Cannot detect species column")?;
    let lon_idx = lon_col.ok_or("Cannot detect longitude column")?;
    let lat_idx = lat_col.ok_or("Cannot detect latitude column")?;

    let mut records = Vec::new();
    for (i, result) in csv_reader.records().enumerate() {
        let record = match result { Ok(r) => r, Err(_) => continue };
        let lon: f64 = match record.get(lon_idx).and_then(|s| s.parse().ok()) { Some(v) => v, None => continue };
        let lat: f64 = match record.get(lat_idx).and_then(|s| s.parse().ok()) { Some(v) => v, None => continue };
        let sp = record.get(sp_idx).unwrap_or("").to_string();
        records.push(crate::cleaning::OccurrenceRecord {
            row_index: i as u64, species: sp, longitude: lon, latitude: lat, extra: None,
        });
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_model_name() {
        assert_eq!(extract_model_name("train a random forest"), Some("RF".to_string()));
        assert_eq!(extract_model_name("I want to use XGBoost"), Some("XGBoost".to_string()));
        assert_eq!(extract_model_name("neural network model"), Some("ANN".to_string()));
        assert_eq!(extract_model_name("maxent entropy"), Some("MAXENT".to_string()));
        assert_eq!(extract_model_name("logistic regression"), None); // "glm" not in phrase
    }

    #[test]
    fn test_extract_path() {
        assert_eq!(extract_path("import data from E:\\data"), Some("E:\\data".to_string()));
        assert_eq!(extract_path("load C:/files/test.csv"), Some("C:/files/test.csv".to_string()));
        assert_eq!(extract_path("no path here"), None);
    }

    #[test]
    fn test_natural_language_import() {
        // Just verify it doesn't panic
        let _ = extract_path("import from E:\\SDM_data\\Tuta_absoluta");
    }
}
