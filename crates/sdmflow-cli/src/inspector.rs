use crate::manifest::{
    Extent, MaxentDistribution, MaxentMetadata, OccurrenceMetadata, RasterMetadata, Resolution,
    SourceMetadata, TableFormat, TableMetadata, VectorMetadata,
};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Request sent to the Python inspector worker.
#[derive(Debug, Serialize)]
struct InspectorRequest {
    operation: String,
    path: String,
}

/// Raw response from the Python inspector worker.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorResponse {
    pub ok: bool,
    pub error: Option<String>,
    pub metadata: Option<RawMetadata>,
    #[serde(default)]
    pub review_codes: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawMetadata {
    pub occurrence: Option<RawOccurrence>,
    pub raster: Option<RawRaster>,
    pub vector: Option<RawVector>,
    pub table: Option<RawTable>,
    pub maxent: Option<RawMaxent>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawOccurrence {
    pub format: String,
    pub row_count: u64,
    pub column_names: Vec<String>,
    pub species_column: Option<String>,
    pub longitude_column: Option<String>,
    pub latitude_column: Option<String>,
    pub crs: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawRaster {
    pub driver: String,
    pub variable_name: String,
    pub scenario: Option<String>,
    pub time_slice: Option<String>,
    pub crs: String,
    pub width: u64,
    pub height: u64,
    pub band_count: u64,
    pub data_type: String,
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
    pub res_x: f64,
    pub res_y: f64,
    pub no_data_value: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawVector {
    pub driver: String,
    pub crs: String,
    pub geometry_types: Vec<String>,
    pub feature_count: u64,
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawTable {
    pub format: String,
    pub row_count: u64,
    pub column_names: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawMaxent {
    pub jar_version: Option<String>,
    pub main_class: String,
    pub minimum_java_major_version: u32,
    pub distribution: String,
}

/// Call the Python inspector worker for a single file.
pub fn inspect_file(python: &Path, path: &Path) -> Result<InspectorResponse, String> {
    let mut child = Command::new(python)
        .arg("-m")
        .arg("sdmflow_inspectors.worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn inspector: {e}"))?;

    let req = InspectorRequest {
        operation: "inspect".to_string(),
        path: path.to_string_lossy().to_string(),
    };

    if let Some(ref mut stdin) = child.stdin {
        serde_json::to_writer(&mut *stdin, &req).map_err(|e| format!("Write error: {e}"))?;
        writeln!(stdin).map_err(|e| format!("Write newline error: {e}"))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Wait error: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Inspector exited {}: {}", output.status, stderr));
    }

    // Parse the first line of stdout as the response
    let reader = BufReader::new(&output.stdout[..]);
    let first_line = reader
        .lines()
        .next()
        .ok_or("Inspector produced no output")?
        .map_err(|e| format!("Read error: {e}"))?;

    serde_json::from_str(&first_line).map_err(|e| format!("Parse error: {e} — line: {first_line}"))
}

/// Convert a raw inspector response into typed SourceMetadata.
pub fn to_source_metadata(raw: &RawMetadata) -> SourceMetadata {
    SourceMetadata {
        occurrence: raw.occurrence.as_ref().map(|o| OccurrenceMetadata {
            format: match o.format.as_str() {
                "CSV" => TableFormat::Csv,
                "TSV" => TableFormat::Tsv,
                "XLSX" => TableFormat::Xlsx,
                "PARQUET" => TableFormat::Parquet,
                "GEOJSON" => TableFormat::Geojson,
                _ => TableFormat::Other,
            },
            row_count: o.row_count,
            column_names: o.column_names.clone(),
            species_column: o.species_column.clone().unwrap_or_default(),
            longitude_column: o.longitude_column.clone().unwrap_or_default(),
            latitude_column: o.latitude_column.clone().unwrap_or_default(),
            crs: o.crs.clone(),
        }),
        raster: raw.raster.as_ref().map(|r| RasterMetadata {
            driver: r.driver.clone(),
            variable_name: r.variable_name.clone(),
            scenario: r.scenario.clone(),
            time_slice: r.time_slice.clone(),
            crs: r.crs.clone(),
            width: r.width,
            height: r.height,
            band_count: r.band_count,
            data_type: r.data_type.clone(),
            extent: Extent {
                xmin: r.xmin,
                ymin: r.ymin,
                xmax: r.xmax,
                ymax: r.ymax,
            },
            resolution: Resolution {
                x: r.res_x,
                y: r.res_y,
            },
            no_data_value: r.no_data_value.clone(),
        }),
        vector: raw.vector.as_ref().map(|v| VectorMetadata {
            driver: v.driver.clone(),
            crs: v.crs.clone(),
            geometry_types: v.geometry_types.clone(),
            feature_count: v.feature_count,
            extent: Extent {
                xmin: v.xmin,
                ymin: v.ymin,
                xmax: v.xmax,
                ymax: v.ymax,
            },
        }),
        table: raw.table.as_ref().map(|t| TableMetadata {
            format: match t.format.as_str() {
                "CSV" => TableFormat::Csv,
                "TSV" => TableFormat::Tsv,
                "XLSX" => TableFormat::Xlsx,
                "PARQUET" => TableFormat::Parquet,
                "GEOJSON" => TableFormat::Geojson,
                _ => TableFormat::Other,
            },
            row_count: t.row_count,
            column_names: t.column_names.clone(),
        }),
        maxent: raw.maxent.as_ref().map(|m| MaxentMetadata {
            jar_version: m.jar_version.clone(),
            main_class: m.main_class.clone(),
            minimum_java_major_version: m.minimum_java_major_version,
            distribution: match m.distribution.as_str() {
                "LOCAL_REGISTERED" => MaxentDistribution::LocalRegistered,
                "BUNDLED_AUDITED" => MaxentDistribution::BundledAudited,
                _ => MaxentDistribution::Unknown,
            },
        }),
        extensions: None,
    }
}
