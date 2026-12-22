mod checkpoint;
mod cleaning;
mod cv;
mod doctor;
mod ensemble;
mod export_cmd;
mod guard;
mod import_cmd;
mod inspector;
mod manifest;
mod model_ann;
mod model_cta;

mod model_maxent;
mod model_rf;
mod model_runner;
use sdmflow_engine::model_trait;
mod model_xgboost;
mod odmap;
mod pa;
mod projection;
mod projection_engine;
mod report;
mod scanner;
mod shell;
mod thinning;
mod tools;
mod tuning;
mod workflow;

use std::env;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
sdmflow

Usage:
  sdmflow <COMMAND>
  sdmflow --help

Commands:
  shell     Legacy data preparation shell
  doctor    Check the local sdmflow environment and resource guard
  import    Import source data (scan paths, detect roles, generate manifest)
  clean     Clean occurrence data (validate, deduplicate, thin)
  export    Export data and generate QGIS maps
  status, pause, resume, diagnose    Unavailable in this build

Shell options:
  sdmflow shell                       Start interactive workflow
  sdmflow shell --species <NAME>      Set species name
  sdmflow shell --project <DIR>       Set project directory

Doctor options:
  sdmflow doctor                  Full environment + resource check
  sdmflow doctor --json           Output as JSON
  sdmflow doctor --resources      Resource guard check only

Import options:
  sdmflow import <PATHS...>          Scan one or more paths
  sdmflow import --recursive <PATHS> Walk directories recursively
  sdmflow import --output <FILE>     Write manifest to specific file
  sdmflow import --python <PATH>     Path to Python executable

Clean options:
  sdmflow clean <CSV>                 Clean occurrence CSV
  sdmflow clean --output <FILE>       Write cleaned CSV to file
  sdmflow clean --thin-km <KM>        Distance thinning (km)
  sdmflow clean --thin-cell <DEG>     Grid-cell thinning (degrees)
  sdmflow clean --species <NAME>      Species name for audit
  sdmflow clean --audit               Generate ODMAP audit table

Export options:
  sdmflow export <CSV>                Export and generate maps (interactive)
  sdmflow export --output-dir <DIR>   Output directory
  sdmflow export --study-area <SHP>   Custom study area SHP/GPKG for M
  sdmflow export --no-maps            Skip map generation
";

fn write_new(path: &Path, data: &str) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    f.write_all(data.as_bytes())?;
    f.flush()
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    match args.first().map(|s| s.as_str()) {
        None | Some("--help") | Some("-h") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("shell") | Some("sh") | Some("") => cmd_shell(&args[1..]),
        Some("doctor") => cmd_doctor(&args[1..]),
        Some("import") => cmd_import(&args[1..]),
        Some("clean") => cmd_clean(&args[1..]),
        Some("export") => cmd_export(&args[1..]),
        Some(cmd @ ("status" | "pause" | "resume" | "diagnose")) => {
            eprintln!("error[SDMFLOW_UNAVAILABLE]: {cmd} is not implemented");
            ExitCode::from(3)
        }
        Some(command) => {
            eprintln!("error[SDMFLOW_UNKNOWN_COMMAND]: unknown command {command:?}");
            eprintln!("Run `sdmflow --help` to list available commands.");
            ExitCode::from(2)
        }
    }
}

fn cmd_shell(args: &[String]) -> ExitCode {
    let mut config = shell::ShellConfig::default();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--species" | "-s" => {
                if i + 1 < args.len() {
                    config.species = args[i + 1].clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--project" | "-p" => {
                if i + 1 < args.len() {
                    config.project_dir = PathBuf::from(&args[i + 1]);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--python" => {
                if i + 1 < args.len() {
                    config.python = PathBuf::from(&args[i + 1]);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            _ => {
                i += 1;
            }
        }
    }

    shell::run_shell(&config);
    ExitCode::SUCCESS
}

fn cmd_doctor(args: &[String]) -> ExitCode {
    let mut json_output = false;
    let mut resources_only = false;

    for arg in args {
        match arg.as_str() {
            "--json" | "-j" => json_output = true,
            "--resources" | "-r" => resources_only = true,
            _ => {}
        }
    }

    let system = doctor::detect_system();
    let tools_info = if resources_only {
        None
    } else {
        Some(tools::detect_tools())
    };
    let config = guard::GuardConfig::default();
    let guard_report = guard::check_resources(&system, &config);

    if json_output {
        let output = serde_json::json!({
            "system": system,
            "tools": tools_info,
            "guard": guard_report,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&output).unwrap_or_default()
        );
        return ExitCode::SUCCESS;
    }

    // Human-readable output
    println!("=== sdmflow doctor ===\n");

    // CPU
    println!("CPU:");
    println!("  Cores: {}", system.cpu.logical_cores);
    println!("  Model: {}", system.cpu.model);
    println!(
        "  Budget: {} cores allocated",
        guard_report.cpu_budget.allocated_cores
    );
    if guard_report.cpu_budget.oversubscribed {
        println!("  ⚠ Oversubscribed: more threads than available cores!");
    }

    // Memory
    println!("\nMemory:");
    println!(
        "  Total:     {:.1} GB",
        system.memory.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
    );
    println!(
        "  Available: {:.1} GB",
        system.memory.available_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
    );
    println!(
        "  Chunk hint: {:.0} MB ({})",
        guard_report.chunk_size_hint.recommended_bytes as f64 / (1024.0 * 1024.0),
        guard_report.chunk_size_hint.reason
    );

    // Disks
    println!("\nDisks:");
    for disk in &system.disks {
        println!(
            "  {}: {:.1} GB free / {:.1} GB total",
            disk.path,
            disk.available_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            disk.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        );
    }
    for warning in &guard_report.disk_warnings {
        println!("  ⚠ {}", warning.message);
    }

    // GPU
    println!("\nGPU:");
    if system.gpus.is_empty() {
        println!("  No GPU detected");
    } else {
        for gpu in &system.gpus {
            println!("  {}: {}", gpu.backend, gpu.device_name);
            if let Some(total) = gpu.memory_total_bytes {
                println!(
                    "    Memory: {:.1} GB total",
                    total as f64 / (1024.0 * 1024.0 * 1024.0)
                );
            }
            if let Some(ref cuda) = gpu.cuda_version {
                println!("    CUDA: {cuda}");
            }
            if let Some(ref driver) = gpu.driver_version {
                println!("    Driver: {driver}");
            }
            println!(
                "    Compatible: {}",
                if gpu.compatible { "yes" } else { "no" }
            );
        }
    }

    // Tools
    if let Some(ref tools_info) = tools_info {
        println!("\nTools:");

        match &tools_info.java {
            Some(j) => println!(
                "  Java {}: {} (major {})",
                j.version, j.path, j.major_version
            ),
            None => println!("  Java: not found"),
        }

        match &tools_info.python {
            Some(p) => {
                println!("  Python {}: {}", p.version, p.path);
                let mut deps = Vec::new();
                if p.has_numpy {
                    deps.push("numpy");
                }
                if p.has_pandas {
                    deps.push("pandas");
                }
                if p.has_geopandas {
                    deps.push("geopandas");
                }
                if !deps.is_empty() {
                    println!("    Packages: {}", deps.join(", "));
                }
            }
            None => println!("  Python: not found"),
        }

        match &tools_info.gdal {
            Some(g) => println!("  GDAL: {}", g.version),
            None => println!("  GDAL: not found"),
        }

        match &tools_info.maxent {
            Some(m) => println!("  MAXENT: {}", m.path),
            None => println!("  MAXENT: not found"),
        }
    }

    // Summary
    println!("\n=== Summary ===");
    if guard_report.safe_to_proceed {
        println!("✓ All resource checks passed. Safe to proceed.");
    } else {
        println!("✗ Resource issues detected:");
        if guard_report.cpu_budget.oversubscribed {
            println!("  - CPU oversubscribed");
        }
        for w in &guard_report.disk_warnings {
            println!("  - {}", w.message);
        }
    }

    ExitCode::SUCCESS
}

fn cmd_import(args: &[String]) -> ExitCode {
    let mut recursive = false;
    let mut output: Option<PathBuf> = None;
    let mut python = PathBuf::from("python");
    let mut paths = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--recursive" | "-r" => {
                recursive = true;
                i += 1;
            }
            "--output" | "-o" => {
                if i + 1 < args.len() {
                    output = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                } else {
                    eprintln!("error: --output requires a file path");
                    return ExitCode::from(1);
                }
            }
            "--python" => {
                if i + 1 < args.len() {
                    python = PathBuf::from(&args[i + 1]);
                    i += 2;
                } else {
                    eprintln!("error: --python requires a path");
                    return ExitCode::from(1);
                }
            }
            other => {
                paths.push(other.to_string());
                i += 1;
            }
        }
    }

    if paths.is_empty() {
        // Read from stdin if no paths given
        let mut buffer = String::new();
        if std::io::Read::read_to_string(&mut std::io::stdin(), &mut buffer).is_ok() {
            paths = scanner::parse_input_paths(&buffer);
        }
    }

    if paths.is_empty() {
        eprintln!("error: no paths provided");
        eprintln!("Usage: sdmflow import <PATHS...>");
        return ExitCode::from(1);
    }

    let raw_input = paths.join("\n");

    match import_cmd::run_import(&raw_input, &python, recursive) {
        Ok(result) => {
            let yaml = serde_yaml::to_string(&result.manifest)
                .unwrap_or_else(|e| format!("YAML serialization error: {e}"));

            // Determine output path
            let out_path = output.unwrap_or_else(|| {
                let manifest_id = &result.manifest.manifest_id;
                PathBuf::from(format!("{manifest_id}.yaml"))
            });

            match write_new(&out_path, &yaml) {
                Ok(()) => {
                    // Print summary
                    let total = result.manifest.sources.len();
                    let ready = result
                        .manifest
                        .sources
                        .iter()
                        .filter(|s| s.status == manifest::ImportStatus::Ready)
                        .count();
                    let review = result
                        .manifest
                        .sources
                        .iter()
                        .filter(|s| s.status == manifest::ImportStatus::ReviewRequired)
                        .count();
                    let blocked = result
                        .manifest
                        .sources
                        .iter()
                        .filter(|s| s.status == manifest::ImportStatus::Blocked)
                        .count();
                    let ignored = result
                        .manifest
                        .sources
                        .iter()
                        .filter(|s| s.status == manifest::ImportStatus::Ignored)
                        .count();

                    println!("Manifest written to: {}", out_path.display());
                    println!(
                        "Sources: {total} total, {ready} ready, {review} review, {blocked} blocked, {ignored} ignored"
                    );
                    println!("Review messages: {}", result.manifest.review_messages.len());

                    for diag in &result.diagnostic_events {
                        eprintln!("[{}] {}", diag.severity, diag.message);
                    }

                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: failed to write manifest: {e}");
                    ExitCode::from(1)
                }
            }
        }
        Err(e) => {
            eprintln!("error[SDMFLOW_IMPORT_FAILED]: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_clean(args: &[String]) -> ExitCode {
    let mut csv_path: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut thin_km: Option<f64> = None;
    let mut thin_cell: Option<f64> = None;
    let mut species = "Unknown species".to_string();
    let mut do_audit = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--output" | "-o" => {
                if i + 1 < args.len() {
                    output = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                } else {
                    eprintln!("error: --output requires a file path");
                    return ExitCode::from(1);
                }
            }
            "--thin-km" => {
                if i + 1 < args.len() {
                    thin_km = args[i + 1].parse().ok();
                    i += 2;
                } else {
                    eprintln!("error: --thin-km requires a number");
                    return ExitCode::from(1);
                }
            }
            "--thin-cell" => {
                if i + 1 < args.len() {
                    thin_cell = args[i + 1].parse().ok();
                    i += 2;
                } else {
                    eprintln!("error: --thin-cell requires a number");
                    return ExitCode::from(1);
                }
            }
            "--species" | "-s" => {
                if i + 1 < args.len() {
                    species = args[i + 1].clone();
                    i += 2;
                } else {
                    eprintln!("error: --species requires a name");
                    return ExitCode::from(1);
                }
            }
            "--audit" | "-a" => {
                do_audit = true;
                i += 1;
            }
            other => {
                if csv_path.is_none() {
                    csv_path = Some(PathBuf::from(other));
                }
                i += 1;
            }
        }
    }

    let csv_path = match csv_path {
        Some(p) => p,
        None => {
            eprintln!("error: no CSV file provided");
            eprintln!("Usage: sdmflow clean <CSV> [--output FILE] [--thin-km KM]");
            return ExitCode::from(1);
        }
    };

    if !csv_path.exists() {
        eprintln!("error: file not found: {}", csv_path.display());
        return ExitCode::from(1);
    }

    // Read CSV
    let file = match std::fs::File::open(&csv_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: cannot open CSV: {e}");
            return ExitCode::from(1);
        }
    };

    let reader = std::io::BufReader::new(file);
    let mut csv_reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(reader);

    // Detect column indices
    let headers = match csv_reader.headers() {
        Ok(h) => h.clone(),
        Err(e) => {
            eprintln!("error: cannot read CSV headers: {e}");
            return ExitCode::from(1);
        }
    };

    let (sp_col, lon_col, lat_col) = detect_csv_columns(&headers);

    let sp_idx = match sp_col {
        Some(i) => i,
        None => {
            eprintln!("error: cannot detect species column in CSV");
            return ExitCode::from(1);
        }
    };
    let lon_idx = match lon_col {
        Some(i) => i,
        None => {
            eprintln!("error: cannot detect longitude column in CSV");
            return ExitCode::from(1);
        }
    };
    let lat_idx = match lat_col {
        Some(i) => i,
        None => {
            eprintln!("error: cannot detect latitude column in CSV");
            return ExitCode::from(1);
        }
    };

    // Parse records
    let mut records = Vec::new();
    for (row_num, result) in csv_reader.records().enumerate() {
        let record = match result {
            Ok(r) => r,
            Err(e) => {
                eprintln!("warning: skipping row {row_num}: {e}");
                continue;
            }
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

        records.push(cleaning::OccurrenceRecord {
            row_index: row_num as u64,
            species: sp,
            longitude: lon,
            latitude: lat,
            extra: None,
        });
    }

    println!(
        "Loaded {} records from {}",
        records.len(),
        csv_path.display()
    );

    // Clean
    let config = cleaning::CleaningConfig::default();
    let (clean_report, cleaned) = cleaning::clean_occurrences(&records, &config);

    println!(
        "Cleaning: {} valid, {} removed ({} duplicates)",
        clean_report.valid_records, clean_report.removed_records, clean_report.duplicates_removed
    );
    for issue in clean_report.issues.iter().take(10) {
        println!("  [{}] {}", issue.code, issue.message);
    }
    if clean_report.issues.len() > 10 {
        println!("  ... and {} more issues", clean_report.issues.len() - 10);
    }

    // Thin
    let (final_records, thin_report) = if let Some(km) = thin_km {
        let thin_records: Vec<thinning::ThinRecord> = cleaned
            .iter()
            .map(|r| thinning::ThinRecord {
                row_index: r.row_index,
                longitude: r.longitude,
                latitude: r.latitude,
            })
            .collect();
        let (kept, report) = thinning::thin_distance(&thin_records, km);
        let final_recs: Vec<cleaning::OccurrenceRecord> =
            kept.iter().map(|&i| cleaned[i].clone()).collect();
        println!(
            "Thinning ({}km): {} -> {} records",
            km, report.input_count, report.output_count
        );
        (final_recs, Some(report))
    } else if let Some(cell) = thin_cell {
        let thin_records: Vec<thinning::ThinRecord> = cleaned
            .iter()
            .map(|r| thinning::ThinRecord {
                row_index: r.row_index,
                longitude: r.longitude,
                latitude: r.latitude,
            })
            .collect();
        let (kept, report) = thinning::thin_grid_cell(&thin_records, cell);
        let final_recs: Vec<cleaning::OccurrenceRecord> =
            kept.iter().map(|&i| cleaned[i].clone()).collect();
        println!(
            "Thinning ({}° cells): {} -> {} records",
            cell, report.input_count, report.output_count
        );
        (final_recs, Some(report))
    } else {
        (cleaned, None)
    };

    // Write output
    let out_path = output.unwrap_or_else(|| {
        let stem = csv_path.file_stem().unwrap_or_default().to_string_lossy();
        PathBuf::from(format!("{stem}_cleaned.csv"))
    });

    let save = || -> Result<(), Box<dyn std::error::Error>> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out_path)?;
        let mut writer = csv::Writer::from_writer(file);
        writer.write_record(["species", "longitude", "latitude"])?;
        for rec in &final_records {
            writer.write_record([
                &rec.species,
                &rec.longitude.to_string(),
                &rec.latitude.to_string(),
            ])?;
        }
        writer.flush()?;
        Ok(())
    };
    if let Err(e) = save() {
        eprintln!("error[SDMFLOW_WRITE_FAILED]: {}: {e}", out_path.display());
        return ExitCode::from(1);
    }
    println!("Cleaned CSV written to: {}", out_path.display());

    // Generate ODMAP audit
    if do_audit {
        let now = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        let mut audit = odmap::new_audit(&species, &now);
        audit.occurrence.total_records = clean_report.total_records;
        audit.occurrence.records_after_cleaning = clean_report.valid_records;
        audit.occurrence.records_after_thinning = final_records.len() as u64;
        audit.occurrence.cleaning_issues = clean_report
            .issues
            .iter()
            .map(|i| format!("[{}] {}", i.code, i.message))
            .collect();
        if let Some(ref tr) = thin_report {
            audit.occurrence.thinning_strategy = Some(format!("{:?}", tr.strategy));
            audit.occurrence.thinning_distance_km = tr.distance_km;
        }

        let audit_path = out_path.with_extension("odmap.yaml");
        match odmap::to_yaml(&audit) {
            Ok(yaml) => match write_new(&audit_path, &yaml) {
                Ok(()) => println!("ODMAP audit written to: {}", audit_path.display()),
                Err(e) => {
                    eprintln!("error[SDMFLOW_WRITE_FAILED]: {e}");
                    return ExitCode::from(1);
                }
            },
            Err(e) => eprintln!("warning: cannot serialize audit: {e}"),
        }
    }

    ExitCode::SUCCESS
}

/// Detect species, longitude, latitude column indices from CSV headers.
fn detect_csv_columns(
    headers: &csv::StringRecord,
) -> (Option<usize>, Option<usize>, Option<usize>) {
    let sp_patterns = [
        "species",
        "sp",
        "species_name",
        "scientificname",
        "scientific_name",
        "taxon",
        "binomial",
    ];
    let lon_patterns = [
        "lon",
        "longitude",
        "long",
        "x",
        "decimal_longitude",
        "decimallongitude",
    ];
    let lat_patterns = [
        "lat",
        "latitude",
        "y",
        "decimal_latitude",
        "decimallatitude",
    ];

    let mut sp_col = None;
    let mut lon_col = None;
    let mut lat_col = None;

    for (i, header) in headers.iter().enumerate() {
        let h = header.to_lowercase();
        if sp_col.is_none() && sp_patterns.iter().any(|p| h.contains(p)) {
            sp_col = Some(i);
        }
        if lon_col.is_none() && lon_patterns.iter().any(|p| h == *p || h.contains(p)) {
            lon_col = Some(i);
        }
        if lat_col.is_none() && lat_patterns.iter().any(|p| h == *p || h.contains(p)) {
            lat_col = Some(i);
        }
    }

    (sp_col, lon_col, lat_col)
}

fn cmd_export(args: &[String]) -> ExitCode {
    let mut csv_path: Option<PathBuf> = None;
    let mut output_dir: Option<PathBuf> = None;
    let mut study_area_shp: Option<PathBuf> = None;
    let mut no_maps = false;
    let mut no_interactive = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--output-dir" | "-o" => {
                if i + 1 < args.len() {
                    output_dir = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                } else {
                    eprintln!("error: --output-dir requires a path");
                    return ExitCode::from(1);
                }
            }
            "--study-area" | "-m" => {
                if i + 1 < args.len() {
                    study_area_shp = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                } else {
                    eprintln!("error: --study-area requires a SHP/GPKG path");
                    return ExitCode::from(1);
                }
            }
            "--no-maps" => {
                no_maps = true;
                i += 1;
            }
            "--batch" => {
                no_interactive = true;
                i += 1;
            }
            other => {
                if csv_path.is_none() {
                    csv_path = Some(PathBuf::from(other));
                }
                i += 1;
            }
        }
    }

    let csv_path = match csv_path {
        Some(p) => p,
        None => {
            eprintln!("error: no cleaned CSV file provided");
            eprintln!("Usage: sdmflow export <cleaned.csv> [--output-dir DIR] [--no-maps]");
            return ExitCode::from(1);
        }
    };

    if !csv_path.exists() {
        eprintln!("error: file not found: {}", csv_path.display());
        return ExitCode::from(1);
    }

    // Load cleaned records
    let records = match load_cleaned_csv(&csv_path) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };

    println!(
        "Loaded {} records from {}",
        records.len(),
        csv_path.display()
    );

    // Get export config
    let project_dir = csv_path.parent().unwrap_or(Path::new("."));
    let mut config = if no_interactive {
        export_cmd::ExportConfig::default()
    } else {
        match export_cmd::prompt_export_config(project_dir) {
            Some(c) => c,
            None => return ExitCode::SUCCESS,
        }
    };

    // Apply CLI overrides
    if let Some(dir) = output_dir {
        config.output_dir = dir;
    }
    if let Some(shp) = study_area_shp {
        config.study_area_shp = Some(shp);
    }
    if no_maps {
        config.generate_maps = false;
    }

    // Run export
    match export_cmd::run_export(&config, &records) {
        Ok(report) => {
            println!("\n=== Export Complete ===");
            println!("Output directory: {}", report.output_dir);
            println!("Exported files:");
            for f in &report.exported_files {
                println!("  [{}] {} — {}", f.file_type, f.path, f.description);
            }
            if let Some(ref cv) = report.cv_report {
                println!(
                    "\nCV: {} strategy, {} folds, {} records",
                    cv.strategy, cv.k_folds, cv.total_records
                );
                for (i, count) in cv.records_per_fold.iter().enumerate() {
                    println!("  Fold {}: {} records", i, count);
                }
            }
            if let Some(ref pa) = report.pa_report {
                println!(
                    "\nBackground: {} strategy, {} points generated",
                    pa.strategy, pa.generated_count
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error[SDMFLOW_EXPORT_FAILED]: {e}");
            ExitCode::from(1)
        }
    }
}

fn load_cleaned_csv(path: &Path) -> Result<Vec<cleaning::OccurrenceRecord>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Cannot open CSV: {e}"))?;
    let reader = std::io::BufReader::new(file);
    let mut csv_reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(reader);

    let headers = csv_reader
        .headers()
        .map_err(|e| format!("Cannot read headers: {e}"))?
        .clone();

    let (sp_col, lon_col, lat_col) = detect_csv_columns(&headers);

    let sp_idx = sp_col.ok_or("Cannot detect species column")?;
    let lon_idx = lon_col.ok_or("Cannot detect longitude column")?;
    let lat_idx = lat_col.ok_or("Cannot detect latitude column")?;

    let mut records = Vec::new();
    for (row_num, result) in csv_reader.records().enumerate() {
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

        records.push(cleaning::OccurrenceRecord {
            row_index: row_num as u64,
            species: sp,
            longitude: lon,
            latitude: lat,
            extra: None,
        });
    }

    Ok(records)
}
