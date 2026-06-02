use serde::{Deserialize, Serialize};

// -- Top-level manifest --

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetManifest {
    pub schema_version: String,
    pub manifest_id: String,
    pub generated_at: String,
    pub scan: ScanInfo,
    pub source_policy: SourcePolicy,
    pub sources: Vec<Source>,
    pub review_messages: Vec<ReviewMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanInfo {
    pub requested_paths: Vec<String>,
    pub scanned_at: String,
    pub scanner_version: String,
    pub recursive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePolicy {
    pub originals_read_only: bool,
    pub derived_outputs_only: bool,
}

// -- Source --

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub source_id: String,
    pub path: String,
    pub source_type: SourceType,
    pub role: Role,
    pub status: ImportStatus,
    pub read_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<SourceMetadata>,
    pub review_message_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceType {
    File,
    Directory,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Role {
    ScanRoot,
    OccurrenceTable,
    PredictorRaster,
    ProjectionRaster,
    StudyAreaVector,
    CvFoldsVector,
    BackgroundVector,
    CvTable,
    MaxentJar,
    Auxiliary,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ImportStatus {
    Ready,
    ReviewRequired,
    Blocked,
    Ignored,
}

// -- Metadata variants --

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<OccurrenceMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raster: Option<RasterMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vector: Option<VectorMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<TableMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maxent: Option<MaxentMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OccurrenceMetadata {
    pub format: TableFormat,
    pub row_count: u64,
    pub column_names: Vec<String>,
    pub species_column: String,
    pub longitude_column: String,
    pub latitude_column: String,
    pub crs: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RasterMetadata {
    pub driver: String,
    pub variable_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenario: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_slice: Option<String>,
    pub crs: String,
    pub width: u64,
    pub height: u64,
    pub band_count: u64,
    pub data_type: String,
    pub extent: Extent,
    pub resolution: Resolution,
    pub no_data_value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorMetadata {
    pub driver: String,
    pub crs: String,
    pub geometry_types: Vec<String>,
    pub feature_count: u64,
    pub extent: Extent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableMetadata {
    pub format: TableFormat,
    pub row_count: u64,
    pub column_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaxentMetadata {
    pub jar_version: Option<String>,
    pub main_class: String,
    pub minimum_java_major_version: u32,
    pub distribution: MaxentDistribution,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Extent {
    pub xmin: f64,
    pub ymin: f64,
    pub xmax: f64,
    pub ymax: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resolution {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TableFormat {
    Csv,
    Tsv,
    Xlsx,
    Parquet,
    Geojson,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MaxentDistribution {
    LocalRegistered,
    BundledAudited,
    Unknown,
}

// -- Review messages --

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewMessage {
    pub message_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    pub code: String,
    pub severity: Severity,
    pub message: String,
    pub suggested_fixes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    Error,
    Warning,
    Info,
}
