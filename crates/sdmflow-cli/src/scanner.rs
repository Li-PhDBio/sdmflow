use crate::manifest::{ImportStatus, Role, SourceType};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// A discovered file before metadata inspection.
#[derive(Debug, Clone)]
pub struct DiscoveredFile {
    pub path: PathBuf,
    pub source_type: SourceType,
    pub role: Role,
    pub status: ImportStatus,
    pub sha256: Option<String>,
    pub review_codes: Vec<String>,
}

/// Parse pasted input paths: handles quotes, multiple paths separated by
/// newlines or semicolons, and trims whitespace.
pub fn parse_input_paths(raw: &str) -> Vec<String> {
    raw.lines()
        .flat_map(|line| line.split(';'))
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

/// Walk a set of paths and discover files. Directories are walked recursively.
pub fn discover_files(paths: &[String], recursive: bool) -> Vec<DiscoveredFile> {
    let mut results = Vec::new();

    for raw_path in paths {
        let path = PathBuf::from(raw_path);

        if !path.exists() {
            results.push(DiscoveredFile {
                path: path.clone(),
                source_type: SourceType::File,
                role: Role::Unknown,
                status: ImportStatus::Blocked,
                sha256: None,
                review_codes: vec!["E-DATA-PATH-NOT-FOUND".to_string()],
            });
            continue;
        }

        if path.is_file() {
            let sha = compute_sha256(&path);
            let (role, status, codes) = classify_file(&path, sha.as_deref());
            results.push(DiscoveredFile {
                path,
                source_type: SourceType::File,
                role,
                status,
                sha256: sha,
                review_codes: codes,
            });
        } else if path.is_dir() {
            // Add the directory itself as SCAN_ROOT
            results.push(DiscoveredFile {
                path: path.clone(),
                source_type: SourceType::Directory,
                role: Role::ScanRoot,
                status: ImportStatus::Ready,
                sha256: None,
                review_codes: vec![],
            });

            let walker = if recursive {
                WalkDir::new(&path)
            } else {
                WalkDir::new(&path).max_depth(1)
            };

            for entry in walker.into_iter().filter_map(|e| e.ok()) {
                if entry.file_type().is_file() {
                    let p = entry.into_path();
                    let sha = compute_sha256(&p);
                    let (role, status, codes) = classify_file(&p, sha.as_deref());
                    results.push(DiscoveredFile {
                        path: p,
                        source_type: SourceType::File,
                        role,
                        status,
                        sha256: sha,
                        review_codes: codes,
                    });
                }
            }
        }
    }

    results
}

/// Compute SHA-256 hex digest for a file.
pub fn compute_sha256(path: &Path) -> Option<String> {
    let data = fs::read(path).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(&data);
    Some(format!("{:x}", hasher.finalize()))
}

/// Classify a file by extension into a role and initial status.
fn classify_file(path: &Path, _sha: Option<&str>) -> (Role, ImportStatus, Vec<String>) {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        // Tabular data → potential occurrence or CV table
        "csv" | "tsv" => (
            Role::OccurrenceTable,
            ImportStatus::ReviewRequired,
            vec!["W-DATA-ROLE-NEEDS-CONFIRMATION".to_string()],
        ),
        "xlsx" | "parquet" => (
            Role::OccurrenceTable,
            ImportStatus::ReviewRequired,
            vec!["W-DATA-ROLE-NEEDS-CONFIRMATION".to_string()],
        ),

        // Raster formats
        "tif" | "tiff" | "asc" | "bil" | "hdr" | "adf" | "img" => {
            let role = guess_raster_role(&name);
            (role, ImportStatus::ReviewRequired, vec![])
        }
        // COG / cloud-optimized
        "cog" => (
            Role::PredictorRaster,
            ImportStatus::ReviewRequired,
            vec![],
        ),

        // Vector formats
        "shp" | "gpkg" | "geojson" | "json" | "kml" | "kmz" | "gdb" => {
            let role = guess_vector_role(&name);
            (role, ImportStatus::ReviewRequired, vec![])
        }

        // MAXENT jar
        "jar" => {
            if name.contains("maxent") {
                (
                    Role::MaxentJar,
                    ImportStatus::ReviewRequired,
                    vec!["W-DATA-MAXENT-LOCAL-JAR".to_string()],
                )
            } else {
                (Role::Auxiliary, ImportStatus::Ignored, vec![])
            }
        }

        // Sidecar / metadata files
        "prj" | "tfw" | "xml" | "ovr" | "aux" | "rrd" => {
            (Role::Auxiliary, ImportStatus::Ignored, vec![])
        }

        // System files
        "ini" | "db" | "lock" | "tmp" | "bak" | "log" => {
            if name == "desktop.ini" {
                (
                    Role::Auxiliary,
                    ImportStatus::Ignored,
                    vec!["I-DATA-IGNORED-AUXILIARY".to_string()],
                )
            } else {
                (Role::Auxiliary, ImportStatus::Ignored, vec![])
            }
        }

        // Anything else
        _ => (Role::Unknown, ImportStatus::Ignored, vec![]),
    }
}

/// Heuristic: guess raster role from filename.
fn guess_raster_role(name: &str) -> Role {
    let lower = name.to_lowercase();
    if lower.contains("proj")
        || lower.contains("future")
        || lower.contains("ssp")
        || lower.contains("rcp")
    {
        Role::ProjectionRaster
    } else {
        Role::PredictorRaster
    }
}

/// Heuristic: guess vector role from filename.
fn guess_vector_role(name: &str) -> Role {
    let lower = name.to_lowercase();
    if lower.contains("study") || lower.contains("accessible") || lower.contains("area") {
        Role::StudyAreaVector
    } else if lower.contains("fold") || lower.contains("cv") {
        Role::CvFoldsVector
    } else if lower.contains("background") || lower.contains("pseudo") || lower.contains("bg") {
        Role::BackgroundVector
    } else {
        Role::StudyAreaVector // default for vectors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_single_path() {
        let paths = parse_input_paths(r#"E:\data\species.csv"#);
        assert_eq!(paths, vec!["E:\\data\\species.csv"]);
    }

    #[test]
    fn test_parse_quoted_path() {
        let paths = parse_input_paths(r#""E:\my data\species.csv""#);
        assert_eq!(paths, vec!["E:\\my data\\species.csv"]);
    }

    #[test]
    fn test_parse_multiple_paths() {
        let input = "E:\\data\\a.csv\nE:\\data\\b.tif";
        let paths = parse_input_paths(input);
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn test_parse_semicolon_separated() {
        let input = "E:\\data\\a.csv; E:\\data\\b.tif";
        let paths = parse_input_paths(input);
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn test_classify_csv() {
        let path = PathBuf::from("occurrences.csv");
        let (role, status, _) = classify_file(&path, None);
        assert_eq!(role, Role::OccurrenceTable);
        assert_eq!(status, ImportStatus::ReviewRequired);
    }

    #[test]
    fn test_classify_raster() {
        let path = PathBuf::from("bio1.tif");
        let (role, _, _) = classify_file(&path, None);
        assert_eq!(role, Role::PredictorRaster);
    }

    #[test]
    fn test_classify_projection_raster() {
        let path = PathBuf::from("bio1_ssp245_2050.tif");
        let (role, _, _) = classify_file(&path, None);
        assert_eq!(role, Role::ProjectionRaster);
    }

    #[test]
    fn test_classify_vector() {
        let path = PathBuf::from("accessible_area.gpkg");
        let (role, _, _) = classify_file(&path, None);
        assert_eq!(role, Role::StudyAreaVector);
    }

    #[test]
    fn test_classify_maxent_jar() {
        let path = PathBuf::from("maxent.jar");
        let (role, status, codes) = classify_file(&path, None);
        assert_eq!(role, Role::MaxentJar);
        assert_eq!(status, ImportStatus::ReviewRequired);
        assert!(codes.contains(&"W-DATA-MAXENT-LOCAL-JAR".to_string()));
    }

    #[test]
    fn test_classify_desktop_ini() {
        let path = PathBuf::from("desktop.ini");
        let (role, status, codes) = classify_file(&path, None);
        assert_eq!(role, Role::Auxiliary);
        assert_eq!(status, ImportStatus::Ignored);
        assert!(codes.contains(&"I-DATA-IGNORED-AUXILIARY".to_string()));
    }

    #[test]
    fn test_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.txt");
        fs::write(&file, "hello world").unwrap();
        let hash = compute_sha256(&file).unwrap();
        assert_eq!(hash.len(), 64);
        // Known SHA-256 of "hello world"
        assert_eq!(
            hash,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
    }
}
