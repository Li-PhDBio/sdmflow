use crate::inspector;
use crate::manifest::*;
use crate::scanner;
use chrono::{Local, SecondsFormat};
use uuid::Uuid;

/// Result of running the import scan.
pub struct ImportResult {
    pub manifest: DatasetManifest,
    pub diagnostic_events: Vec<DiagnosticEvent>,
}

/// Minimal diagnostic event for import-stage issues.
#[derive(Debug, Clone)]
pub struct DiagnosticEvent {
    pub _code: String,
    pub severity: String,
    pub message: String,
}

/// Run the full import scan: parse inputs → walk → hash → inspect → build manifest.
pub fn run_import(
    raw_input: &str,
    python: &std::path::Path,
    recursive: bool,
) -> Result<ImportResult, String> {
    let paths = scanner::parse_input_paths(raw_input);
    if paths.is_empty() {
        return Err("No paths provided. Paste one or more file or directory paths.".to_string());
    }

    let discovered = scanner::discover_files(&paths, recursive);
    let now = Local::now().to_rfc3339_opts(SecondsFormat::Secs, false);
    let manifest_id = format!(
        "manifest-{}",
        Uuid::new_v4().to_string().split('-').next().unwrap()
    );

    let mut sources = Vec::new();
    let mut review_messages = Vec::new();
    let mut diagnostics = Vec::new();
    let mut review_counter: u32 = 0;

    for disc in &discovered {
        let source_id = format!(
            "src-{}",
            Uuid::new_v4().to_string().split('-').next().unwrap()
        );
        let mut review_ids = Vec::new();

        // Emit review messages from scanner-level codes
        for code in &disc.review_codes {
            review_counter += 1;
            let msg_id = format!("review-{:04}", review_counter);
            review_ids.push(msg_id.clone());
            review_messages.push(ReviewMessage {
                message_id: msg_id,
                source_id: Some(source_id.clone()),
                code: code.clone(),
                severity: classify_severity(code),
                message: describe_code(code),
                suggested_fixes: suggest_fix(code),
                extensions: None,
            });
        }

        // If file has a modeling role, call Python inspector for metadata
        let metadata = if disc.source_type == SourceType::File && needs_inspection(&disc.role) {
            match inspector::inspect_file(python, &disc.path) {
                Ok(resp) if resp.ok => {
                    if let Some(raw_meta) = resp.metadata {
                        let meta = inspector::to_source_metadata(&raw_meta);
                        // Merge any review codes from the inspector
                        for code in &resp.review_codes {
                            review_counter += 1;
                            let msg_id = format!("review-{:04}", review_counter);
                            review_ids.push(msg_id.clone());
                            review_messages.push(ReviewMessage {
                                message_id: msg_id,
                                source_id: Some(source_id.clone()),
                                code: code.clone(),
                                severity: classify_severity(code),
                                message: describe_code(code),
                                suggested_fixes: suggest_fix(code),
                                extensions: None,
                            });
                        }
                        Some(meta)
                    } else {
                        None
                    }
                }
                Ok(resp) => {
                    diagnostics.push(DiagnosticEvent {
                        _code: "W-DATA-INSPECTOR-FAILED".to_string(),
                        severity: "WARNING".to_string(),
                        message: format!(
                            "Inspector failed for {}: {}",
                            disc.path.display(),
                            resp.error.unwrap_or_default()
                        ),
                    });
                    None
                }
                Err(e) => {
                    diagnostics.push(DiagnosticEvent {
                        _code: "W-DATA-INSPECTOR-ERROR".to_string(),
                        severity: "WARNING".to_string(),
                        message: format!("Inspector error for {}: {e}", disc.path.display()),
                    });
                    None
                }
            }
        } else {
            None
        };

        // If metadata reveals issues, update status
        let mut status = disc.status.clone();
        if let Some(ref meta) = metadata {
            // Check occurrence: if species/lat/lon columns not found → BLOCKED
            if let Some(ref occ) = meta.occurrence {
                if occ.species_column.is_empty()
                    || occ.longitude_column.is_empty()
                    || occ.latitude_column.is_empty()
                {
                    status = ImportStatus::Blocked;
                    review_counter += 1;
                    let msg_id = format!("review-{:04}", review_counter);
                    review_ids.push(msg_id.clone());
                    review_messages.push(ReviewMessage {
                        message_id: msg_id,
                        source_id: Some(source_id.clone()),
                        code: "E-DATA-COLUMN-NOT-FOUND".to_string(),
                        severity: Severity::Error,
                        message: "Could not detect species/longitude/latitude columns.".to_string(),
                        suggested_fixes: vec![
                            "Check that the CSV has recognizable column headers (species, lon, lat, etc.).".to_string(),
                            "Rename columns or provide a column mapping in the manifest.".to_string(),
                        ],
                        extensions: None,
                    });
                }
            }
        }

        sources.push(Source {
            source_id,
            path: disc.path.to_string_lossy().to_string(),
            source_type: disc.source_type.clone(),
            role: disc.role.clone(),
            status,
            read_only: true,
            sha256: disc.sha256.clone(),
            metadata,
            review_message_ids: review_ids,
            extensions: None,
        });
    }

    let manifest = DatasetManifest {
        schema_version: "1.0.0".to_string(),
        manifest_id,
        generated_at: now.clone(),
        scan: ScanInfo {
            requested_paths: paths,
            scanned_at: now,
            scanner_version: "0.1.0".to_string(),
            recursive,
        },
        source_policy: SourcePolicy {
            originals_read_only: true,
            derived_outputs_only: true,
        },
        sources,
        review_messages,
        extensions: None,
    };

    Ok(ImportResult {
        manifest,
        diagnostic_events: diagnostics,
    })
}

/// Does this role require metadata inspection?
fn needs_inspection(role: &Role) -> bool {
    matches!(
        role,
        Role::OccurrenceTable
            | Role::PredictorRaster
            | Role::ProjectionRaster
            | Role::StudyAreaVector
            | Role::CvFoldsVector
            | Role::BackgroundVector
            | Role::CvTable
            | Role::MaxentJar
    )
}

fn classify_severity(code: &str) -> Severity {
    if code.starts_with('E') {
        Severity::Error
    } else if code.starts_with('W') {
        Severity::Warning
    } else {
        Severity::Info
    }
}

fn describe_code(code: &str) -> String {
    match code {
        "E-DATA-PATH-NOT-FOUND" => "Path does not exist.".to_string(),
        "E-DATA-COLUMN-NOT-FOUND" => "Required column not found in table.".to_string(),
        "W-DATA-ROLE-NEEDS-CONFIRMATION" => "File role needs manual confirmation.".to_string(),
        "W-DATA-MAXENT-LOCAL-JAR" => {
            "Local MAXENT JAR detected; confirm distribution terms.".to_string()
        }
        "I-DATA-IGNORED-AUXILIARY" => "Auxiliary file, ignored for modeling.".to_string(),
        _ => format!("Diagnostic: {code}"),
    }
}

fn suggest_fix(code: &str) -> Vec<String> {
    match code {
        "E-DATA-PATH-NOT-FOUND" => {
            vec!["Verify the path is correct and the file exists.".to_string()]
        }
        "E-DATA-COLUMN-NOT-FOUND" => vec![
            "Check CSV column headers for species/lon/lat.".to_string(),
            "Rename columns or provide a column mapping.".to_string(),
        ],
        "W-DATA-ROLE-NEEDS-CONFIRMATION" => {
            vec!["Confirm the file role before modeling.".to_string()]
        }
        "W-DATA-MAXENT-LOCAL-JAR" => vec![
            "Confirm local use complies with MAXENT distribution terms.".to_string(),
            "Record the approved SHA-256 in the project configuration.".to_string(),
        ],
        "I-DATA-IGNORED-AUXILIARY" => vec![],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_needs_inspection() {
        assert!(needs_inspection(&Role::OccurrenceTable));
        assert!(needs_inspection(&Role::PredictorRaster));
        assert!(!needs_inspection(&Role::ScanRoot));
        assert!(!needs_inspection(&Role::Auxiliary));
        assert!(!needs_inspection(&Role::Unknown));
    }

    #[test]
    fn test_classify_severity() {
        assert!(matches!(
            classify_severity("E-DATA-PATH-NOT-FOUND"),
            Severity::Error
        ));
        assert!(matches!(
            classify_severity("W-DATA-MAXENT-LOCAL-JAR"),
            Severity::Warning
        ));
        assert!(matches!(
            classify_severity("I-DATA-IGNORED-AUXILIARY"),
            Severity::Info
        ));
    }
}
