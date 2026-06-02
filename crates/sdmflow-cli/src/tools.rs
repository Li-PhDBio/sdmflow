/// External tool detection: Java, Python, MAXENT JAR, GDAL, R.
use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct ToolsReport {
    pub java: Option<JavaInfo>,
    pub python: Option<PythonInfo>,
    pub maxent: Option<MaxentInfo>,
    pub gdal: Option<GdalInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JavaInfo {
    pub version: String,
    pub path: String,
    pub major_version: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct PythonInfo {
    pub version: String,
    pub path: String,
    pub has_numpy: bool,
    pub has_pandas: bool,
    pub has_geopandas: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MaxentInfo {
    pub path: String,
    pub version: Option<String>,
    pub main_class: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GdalInfo {
    pub version: String,
    pub path: Option<String>,
}

/// Detect all external tools.
pub fn detect_tools() -> ToolsReport {
    ToolsReport {
        java: detect_java(),
        python: detect_python(),
        maxent: detect_maxent(),
        gdal: detect_gdal(),
    }
}

/// Detect Java installation.
fn detect_java() -> Option<JavaInfo> {
    let output = Command::new("java").arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout.lines().next()?;
    // Parse version: "openjdk 11.0.31" or "java 11.0.31"
    let version = first_line.to_string();
    let major = parse_java_major(&version)?;

    // Get java path
    let path_output = Command::new("where").arg("java").output().ok()?;
    let path = String::from_utf8_lossy(&path_output.stdout)
        .lines()
        .next()
        .unwrap_or("java")
        .to_string();

    Some(JavaInfo {
        version,
        path,
        major_version: major,
    })
}

fn parse_java_major(version_str: &str) -> Option<u32> {
    // "openjdk 11.0.31" -> 11, "21.0.1" -> 21
    let parts: Vec<&str> = version_str.split_whitespace().collect();
    for part in &parts {
        // Skip non-version words
        if part.contains('.') {
            let major_str = part.split('.').next()?;
            return major_str.parse().ok();
        }
        // Java 21+ uses "21" format without dots
        if let Ok(n) = part.parse::<u32>() {
            if n >= 8 {
                return Some(n);
            }
        }
    }
    None
}

/// Detect Python installation.
fn detect_python() -> Option<PythonInfo> {
    // Try python3 first, then python
    let (python_cmd, output) = if let Ok(out) = Command::new("python3")
        .args(["--version"])
        .output()
    {
        ("python3", out)
    } else {
        let out = Command::new("python").arg("--version").output().ok()?;
        ("python", out)
    };

    if !output.status.success() {
        return None;
    }

    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();

    // Get python path
    let path_output = Command::new("where").arg(python_cmd).output().ok()?;
    let path = String::from_utf8_lossy(&path_output.stdout)
        .lines()
        .next()
        .unwrap_or(python_cmd)
        .to_string();

    // Check for key packages
    let has_numpy = check_python_package(python_cmd, "numpy");
    let has_pandas = check_python_package(python_cmd, "pandas");
    let has_geopandas = check_python_package(python_cmd, "geopandas");

    Some(PythonInfo {
        version,
        path,
        has_numpy,
        has_pandas,
        has_geopandas,
    })
}

fn check_python_package(python_cmd: &str, package: &str) -> bool {
    Command::new(python_cmd)
        .args(["-c", &format!("import {package}")])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Detect MAXENT JAR in common locations.
fn detect_maxent() -> Option<MaxentInfo> {
    let search_paths = [
        // Common locations
        "C:/maxent/maxent.jar",
        "D:/maxent/maxent.jar",
        "E:/maxent/maxent.jar",
        "C:/tools/maxent/maxent.jar",
        "D:/tools/maxent/maxent.jar",
        "E:/tools/maxent/maxent.jar",
    ];

    for path_str in &search_paths {
        let path = Path::new(path_str);
        if path.exists() {
            return Some(MaxentInfo {
                path: path.to_string_lossy().to_string(),
                version: None,
                main_class: "density.MaxEnt".to_string(),
            });
        }
    }

    // Also check PATH for maxent.jar
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in path_env.split(';') {
            let jar_path = Path::new(dir).join("maxent.jar");
            if jar_path.exists() {
                return Some(MaxentInfo {
                    path: jar_path.to_string_lossy().to_string(),
                    version: None,
                    main_class: "density.MaxEnt".to_string(),
                });
            }
        }
    }

    None
}

/// Detect GDAL installation.
fn detect_gdal() -> Option<GdalInfo> {
    // Try gdalinfo in PATH first, then common QGIS locations
    let output = Command::new("gdalinfo").arg("--version").output();

    let output = match output {
        Ok(o) if o.status.success() => o,
        _ => {
            // Try QGIS default location
            let qgis_gdal = "D:/QGIS/bin/gdalinfo.exe";
            if std::path::Path::new(qgis_gdal).exists() {
                Command::new(qgis_gdal)
                    .arg("--version")
                    .output()
                    .ok()
                    .filter(|o| o.status.success())?
            } else {
                return None;
            }
        }
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let version = stdout
        .lines()
        .next()
        .unwrap_or("unknown")
        .to_string();

    // Get gdalinfo path
    let path = Command::new("where")
        .arg("gdalinfo")
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(|s| s.to_string())
        })
        .or_else(|| {
            let qgis_path = "D:/QGIS/bin/gdalinfo.exe";
            if std::path::Path::new(qgis_path).exists() {
                Some(qgis_path.to_string())
            } else {
                None
            }
        });

    Some(GdalInfo { version, path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_java_major() {
        assert_eq!(parse_java_major("openjdk 11.0.31 2026-04-21"), Some(11));
        assert_eq!(parse_java_major("openjdk 21.0.1 2023-10-17"), Some(21));
        assert_eq!(parse_java_major("java 17"), Some(17));
        assert_eq!(parse_java_major("not a version"), None);
    }

    #[test]
    fn test_detect_java() {
        // Java 11 is installed on this system
        let java = detect_java();
        assert!(java.is_some(), "Java should be detected");
        let j = java.unwrap();
        assert!(j.major_version >= 11);
    }

    #[test]
    fn test_detect_python() {
        let python = detect_python();
        assert!(python.is_some(), "Python should be detected");
        let p = python.unwrap();
        assert!(p.version.contains("3."));
    }

    #[test]
    fn test_detect_gdal() {
        // GDAL may not be in PATH in all environments
        let gdal = detect_gdal();
        // Only assert if gdalinfo is actually in PATH
        if Command::new("gdalinfo").arg("--version").output().is_ok() {
            assert!(gdal.is_some(), "GDAL should be detected when in PATH");
        }
    }

    #[test]
    fn test_detect_tools() {
        let tools = detect_tools();
        assert!(tools.java.is_some(), "Java should be detected");
        assert!(tools.python.is_some(), "Python should be detected");
    }
}
