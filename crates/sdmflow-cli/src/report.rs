//! ODMAP report generation: HTML, Markdown, JSON, CSV.
//!
//! Generates standardized SDM reports following the ODMAP framework
//! (Zurell et al. 2020).

#![allow(dead_code)]

use crate::odmap::OdmapAudit;
use serde::{Deserialize, Serialize};

/// Report format.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReportFormat {
    Html,
    Markdown,
    Json,
    Csv,
}

/// Report configuration.
#[derive(Debug, Clone)]
pub struct ReportConfig {
    pub formats: Vec<ReportFormat>,
    pub output_dir: String,
    pub title: String,
    pub include_charts: bool,
}

impl Default for ReportConfig {
    fn default() -> Self {
        Self {
            formats: vec![
                ReportFormat::Html,
                ReportFormat::Markdown,
                ReportFormat::Json,
                ReportFormat::Csv,
            ],
            output_dir: "sdm_output/reports".to_string(),
            title: "SDM ODMAP Report".to_string(),
            include_charts: true,
        }
    }
}

/// Model evaluation summary for reports.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSummary {
    pub model_name: String,
    pub mean_auc: f64,
    pub mean_tss: f64,
    pub mean_kappa: f64,
    pub n_folds: u32,
    pub variable_importance: Vec<(String, f64)>,
}

/// Scenario projection summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioSummary {
    pub scenario: String,
    pub time_period: String,
    pub mean_suitable_area_km2: f64,
    pub change_from_current_pct: f64,
    pub centroid_shift_km: f64,
}

/// Full report data.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportData {
    pub odmap: OdmapAudit,
    pub models: Vec<ModelSummary>,
    pub scenarios: Vec<ScenarioSummary>,
    pub generated_at: String,
}

/// Generate all configured report formats.
pub fn generate_reports(data: &ReportData, config: &ReportConfig) -> Result<Vec<String>, String> {
    use std::fs;

    fs::create_dir_all(&config.output_dir).map_err(|e| format!("Cannot create report dir: {e}"))?;

    let mut files = Vec::new();

    for format in &config.formats {
        let path = match format {
            ReportFormat::Html => {
                let path = format!("{}/odmap_report.html", config.output_dir);
                let content = generate_html(data, config)?;
                fs::write(&path, content).map_err(|e| format!("Write error: {e}"))?;
                path
            }
            ReportFormat::Markdown => {
                let path = format!("{}/odmap_report.md", config.output_dir);
                let content = generate_markdown(data, config)?;
                fs::write(&path, content).map_err(|e| format!("Write error: {e}"))?;
                path
            }
            ReportFormat::Json => {
                let path = format!("{}/odmap_report.json", config.output_dir);
                let content =
                    serde_json::to_string_pretty(data).map_err(|e| format!("JSON error: {e}"))?;
                fs::write(&path, content).map_err(|e| format!("Write error: {e}"))?;
                path
            }
            ReportFormat::Csv => {
                let path = format!("{}/odmap_report.csv", config.output_dir);
                let content = generate_csv(data)?;
                fs::write(&path, content).map_err(|e| format!("Write error: {e}"))?;
                path
            }
        };
        files.push(path);
    }

    Ok(files)
}

fn generate_html(data: &ReportData, config: &ReportConfig) -> Result<String, String> {
    let mut html = String::new();

    html.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n");
    html.push_str("<meta charset=\"UTF-8\">\n");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n");
    html.push_str(&format!("<title>{}</title>\n", config.title));
    html.push_str("<style>\n");
    html.push_str("body { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; max-width: 1200px; margin: 0 auto; padding: 20px; background: #f5f5f5; }\n");
    html.push_str(
        "h1 { color: #2c3e50; border-bottom: 3px solid #3498db; padding-bottom: 10px; }\n",
    );
    html.push_str("h2 { color: #34495e; margin-top: 30px; }\n");
    html.push_str("table { border-collapse: collapse; width: 100%; margin: 15px 0; background: white; box-shadow: 0 1px 3px rgba(0,0,0,0.1); }\n");
    html.push_str("th, td { border: 1px solid #ddd; padding: 10px; text-align: left; }\n");
    html.push_str("th { background: #3498db; color: white; }\n");
    html.push_str("tr:nth-child(even) { background: #f9f9f9; }\n");
    html.push_str(".metric { display: inline-block; background: white; padding: 15px; margin: 5px; border-radius: 8px; box-shadow: 0 1px 3px rgba(0,0,0,0.1); min-width: 150px; text-align: center; }\n");
    html.push_str(".metric-value { font-size: 24px; font-weight: bold; color: #2c3e50; }\n");
    html.push_str(".metric-label { font-size: 12px; color: #7f8c8d; }\n");
    html.push_str(".good { color: #27ae60; }\n");
    html.push_str(".warning { color: #f39c12; }\n");
    html.push_str(".bad { color: #e74c3c; }\n");
    html.push_str("</style>\n</head>\n<body>\n");

    // Title
    html.push_str(&format!("<h1>{}</h1>\n", config.title));
    html.push_str(&format!(
        "<p><em>Generated: {}</em></p>\n",
        data.generated_at
    ));

    // O section: Occurrence
    html.push_str("<h2>O — Occurrence Data</h2>\n");
    html.push_str(&format!(
        "<p><strong>Species:</strong> {}</p>\n",
        data.odmap.species
    ));
    html.push_str("<div class=\"metrics\">\n");
    html.push_str(&format!("<div class=\"metric\"><div class=\"metric-value\">{}</div><div class=\"metric-label\">Total Records</div></div>\n", data.odmap.occurrence.total_records));
    html.push_str(&format!("<div class=\"metric\"><div class=\"metric-value\">{}</div><div class=\"metric-label\">After Cleaning</div></div>\n", data.odmap.occurrence.records_after_cleaning));
    html.push_str(&format!("<div class=\"metric\"><div class=\"metric-value\">{}</div><div class=\"metric-label\">After Thinning</div></div>\n", data.odmap.occurrence.records_after_thinning));
    html.push_str(&format!("<div class=\"metric\"><div class=\"metric-value\">{}</div><div class=\"metric-label\">CRS</div></div>\n", data.odmap.occurrence.coordinate_system));
    html.push_str("</div>\n");

    // D section: Design
    html.push_str("<h2>D — Design</h2>\n");
    html.push_str("<table>\n<tr><th>Parameter</th><th>Value</th></tr>\n");
    if let Some(ref desc) = data.odmap.design.study_area_description {
        html.push_str(&format!("<tr><td>Study Area</td><td>{}</td></tr>\n", desc));
    }
    if let Some(ref pa) = data.odmap.design.pa_strategy {
        html.push_str(&format!("<tr><td>PA Strategy</td><td>{}</td></tr>\n", pa));
    }
    if let Some(ref cv) = data.odmap.design.cv_strategy {
        html.push_str(&format!("<tr><td>CV Strategy</td><td>{}</td></tr>\n", cv));
    }
    if let Some(folds) = data.odmap.design.cv_folds {
        html.push_str(&format!("<tr><td>CV Folds</td><td>{}</td></tr>\n", folds));
    }
    html.push_str("</table>\n");

    // M section: Model
    html.push_str("<h2>M — Model</h2>\n");
    if !data.models.is_empty() {
        html.push_str("<table>\n<tr><th>Model</th><th>AUC</th><th>TSS</th><th>Kappa</th></tr>\n");
        for m in &data.models {
            let auc_class = if m.mean_auc >= 0.8 {
                "good"
            } else if m.mean_auc >= 0.7 {
                "warning"
            } else {
                "bad"
            };
            let tss_class = if m.mean_tss >= 0.6 {
                "good"
            } else if m.mean_tss >= 0.4 {
                "warning"
            } else {
                "bad"
            };
            html.push_str(&format!(
                "<tr><td>{}</td><td class=\"{}\">{:.3}</td><td class=\"{}\">{:.3}</td><td>{:.3}</td></tr>\n",
                m.model_name, auc_class, m.mean_auc, tss_class, m.mean_tss, m.mean_kappa
            ));
        }
        html.push_str("</table>\n");

        // Variable importance
        if !data.models[0].variable_importance.is_empty() {
            html.push_str("<h3>Variable Importance</h3>\n");
            html.push_str("<table>\n<tr><th>Variable</th><th>Importance</th></tr>\n");
            let mut vars: Vec<_> = data.models[0].variable_importance.clone();
            vars.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            for (name, imp) in vars.iter().take(10) {
                html.push_str(&format!("<tr><td>{}</td><td>{:.4}</td></tr>\n", name, imp));
            }
            html.push_str("</table>\n");
        }
    }

    // A section: Algorithm
    html.push_str("<h2>A — Algorithm</h2>\n");
    if let Some(ref tuning) = data.odmap.model.tuning_method {
        html.push_str(&format!("<p><strong>Tuning:</strong> {}</p>\n", tuning));
    }
    if !data.odmap.model.evaluation_metrics.is_empty() {
        html.push_str(&format!(
            "<p><strong>Metrics:</strong> {}</p>\n",
            data.odmap.model.evaluation_metrics.join(", ")
        ));
    }
    if let Some(ref ensemble) = data.odmap.model.ensemble_method {
        html.push_str(&format!("<p><strong>Ensemble:</strong> {}</p>\n", ensemble));
    }

    // P section: Projection
    html.push_str("<h2>P — Projection</h2>\n");
    if !data.scenarios.is_empty() {
        html.push_str("<table>\n<tr><th>Scenario</th><th>Time</th><th>Area (km²)</th><th>Change (%)</th><th>Centroid Shift (km)</th></tr>\n");
        for s in &data.scenarios {
            html.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{:.0}</td><td>{:+.1}%</td><td>{:.1}</td></tr>\n",
                s.scenario,
                s.time_period,
                s.mean_suitable_area_km2,
                s.change_from_current_pct,
                s.centroid_shift_km
            ));
        }
        html.push_str("</table>\n");
    }

    html.push_str("</body>\n</html>");
    Ok(html)
}

fn generate_markdown(data: &ReportData, config: &ReportConfig) -> Result<String, String> {
    let mut md = String::new();

    md.push_str(&format!("# {}\n\n", config.title));
    md.push_str(&format!("*Generated: {}*\n\n", data.generated_at));

    // O
    md.push_str("## O — Occurrence Data\n\n");
    md.push_str(&format!("- **Species:** {}\n", data.odmap.species));
    md.push_str(&format!(
        "- **Total records:** {}\n",
        data.odmap.occurrence.total_records
    ));
    md.push_str(&format!(
        "- **After cleaning:** {}\n",
        data.odmap.occurrence.records_after_cleaning
    ));
    md.push_str(&format!(
        "- **After thinning:** {}\n",
        data.odmap.occurrence.records_after_thinning
    ));
    md.push_str(&format!(
        "- **CRS:** {}\n",
        data.odmap.occurrence.coordinate_system
    ));
    if let Some(ref strategy) = data.odmap.occurrence.thinning_strategy {
        md.push_str(&format!(
            "- **Thinning:** {} ({:.0} km)\n",
            strategy,
            data.odmap.occurrence.thinning_distance_km.unwrap_or(0.0)
        ));
    }

    // D
    md.push_str("\n## D — Design\n\n");
    if let Some(ref desc) = data.odmap.design.study_area_description {
        md.push_str(&format!("- **Study area:** {}\n", desc));
    }
    if let Some(ref pa) = data.odmap.design.pa_strategy {
        md.push_str(&format!("- **PA strategy:** {}\n", pa));
    }
    if let Some(folds) = data.odmap.design.cv_folds {
        md.push_str(&format!("- **CV folds:** {}\n", folds));
    }

    // M
    md.push_str("\n## M — Model\n\n");
    if !data.models.is_empty() {
        md.push_str("| Model | AUC | TSS | Kappa |\n");
        md.push_str("|-------|-----|-----|-------|\n");
        for m in &data.models {
            md.push_str(&format!(
                "| {} | {:.3} | {:.3} | {:.3} |\n",
                m.model_name, m.mean_auc, m.mean_tss, m.mean_kappa
            ));
        }

        if !data.models[0].variable_importance.is_empty() {
            md.push_str("\n### Variable Importance\n\n");
            md.push_str("| Variable | Importance |\n");
            md.push_str("|----------|------------|\n");
            let mut vars: Vec<_> = data.models[0].variable_importance.clone();
            vars.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            for (name, imp) in vars.iter().take(10) {
                md.push_str(&format!("| {} | {:.4} |\n", name, imp));
            }
        }
    }

    // A
    md.push_str("\n## A — Algorithm\n\n");
    if let Some(ref tuning) = data.odmap.model.tuning_method {
        md.push_str(&format!("- **Tuning:** {}\n", tuning));
    }
    if let Some(ref ensemble) = data.odmap.model.ensemble_method {
        md.push_str(&format!("- **Ensemble:** {}\n", ensemble));
    }

    // P
    md.push_str("\n## P — Projection\n\n");
    if !data.scenarios.is_empty() {
        md.push_str("| Scenario | Time | Area (km²) | Change | Centroid Shift |\n");
        md.push_str("|----------|------|------------|--------|----------------|\n");
        for s in &data.scenarios {
            md.push_str(&format!(
                "| {} | {} | {:.0} | {:+.1}% | {:.1} km |\n",
                s.scenario,
                s.time_period,
                s.mean_suitable_area_km2,
                s.change_from_current_pct,
                s.centroid_shift_km
            ));
        }
    }

    Ok(md)
}

fn generate_csv(data: &ReportData) -> Result<String, String> {
    let mut csv = String::new();

    // Header
    csv.push_str("section,parameter,value\n");

    // O
    csv.push_str(&format!("O,species,{}\n", data.odmap.species));
    csv.push_str(&format!(
        "O,total_records,{}\n",
        data.odmap.occurrence.total_records
    ));
    csv.push_str(&format!(
        "O,records_after_cleaning,{}\n",
        data.odmap.occurrence.records_after_cleaning
    ));
    csv.push_str(&format!(
        "O,records_after_thinning,{}\n",
        data.odmap.occurrence.records_after_thinning
    ));
    csv.push_str(&format!(
        "O,coordinate_system,{}\n",
        data.odmap.occurrence.coordinate_system
    ));

    // D
    if let Some(ref pa) = data.odmap.design.pa_strategy {
        csv.push_str(&format!("D,pa_strategy,{}\n", pa));
    }
    if let Some(folds) = data.odmap.design.cv_folds {
        csv.push_str(&format!("D,cv_folds,{}\n", folds));
    }

    // M - models
    for m in &data.models {
        csv.push_str(&format!("M,{}_auc,{:.4}\n", m.model_name, m.mean_auc));
        csv.push_str(&format!("M,{}_tss,{:.4}\n", m.model_name, m.mean_tss));
        csv.push_str(&format!("M,{}_kappa,{:.4}\n", m.model_name, m.mean_kappa));
    }

    // P - scenarios
    for s in &data.scenarios {
        csv.push_str(&format!(
            "P,{}_area_km2,{:.0}\n",
            s.scenario, s.mean_suitable_area_km2
        ));
        csv.push_str(&format!(
            "P,{}_change_pct,{:+.1}\n",
            s.scenario, s.change_from_current_pct
        ));
        csv.push_str(&format!(
            "P,{}_centroid_shift_km,{:.1}\n",
            s.scenario, s.centroid_shift_km
        ));
    }

    Ok(csv)
}

/// Generate QML style for suitability maps.
pub fn suitability_qml() -> &'static str {
    r##"<!DOCTYPE qgis PUBLIC 'http://mrcc.com/qgis.dtd' 'SYSTEM'>
<qgis version="3.34" minScale="1e+08" maxScale="0">
  <pipe>
    <rasterrenderer opacity="1" type="singlebandpseudocolor" band="1">
      <rasterTransparency/>
      <minMaxOrigin>MinMax</minMaxOrigin>
      <colorramp type="gradient" name="source">
        <prop k="color1" v="215,25,28,255"/>
        <prop k="color2" v="26,150,65,255"/>
        <prop k="discrete" v="0"/>
        <prop k="stops" v="0.25;253,174,97,255:0.5;255,255,191,255:0.75;166,217,106,255"/>
      </colorramp>
      <rastershader classificationMethod="Continuous">
        <item value="0" label="0 (Unsuitable)" color="#d71c1c"/>
        <item value="0.25" label="0.25" color="#fdae61"/>
        <item value="0.5" label="0.5 (Moderate)" color="#ffffbf"/>
        <item value="0.75" label="0.75" color="#a6d96a"/>
        <item value="1" label="1 (Highly Suitable)" color="#1a9641"/>
      </rastershader>
    </rasterrenderer>
  </pipe>
</qgis>"##
}

/// Generate QML style for uncertainty maps.
pub fn uncertainty_qml() -> &'static str {
    r##"<!DOCTYPE qgis PUBLIC 'http://mrcc.com/qgis.dtd' 'SYSTEM'>
<qgis version="3.34" minScale="1e+08" maxScale="0">
  <pipe>
    <rasterrenderer opacity="1" type="singlebandpseudocolor" band="1">
      <rasterTransparency/>
      <minMaxOrigin>MinMax</minMaxOrigin>
      <colorramp type="gradient" name="source">
        <prop k="color1" v="49,54,149,255"/>
        <prop k="color2" v="165,0,38,255"/>
        <prop k="discrete" v="0"/>
        <prop k="stops" v="0.25;69,117,180,255:0.5;255,255,191,255:0.75;254,178,76,255"/>
      </colorramp>
      <rastershader classificationMethod="Continuous">
        <item value="0" label="Low Uncertainty" color="#313695"/>
        <item value="0.25" label="" color="#4575b4"/>
        <item value="0.5" label="Medium" color="#ffffbf"/>
        <item value="0.75" label="" color="#feae4c"/>
        <item value="1" label="High Uncertainty" color="#a50026"/>
      </rastershader>
    </rasterrenderer>
  </pipe>
</qgis>"##
}

/// Generate QML style for MESS/ExDet maps.
pub fn mess_qml() -> &'static str {
    r##"<!DOCTYPE qgis PUBLIC 'http://mrcc.com/qgis.dtd' 'SYSTEM'>
<qgis version="3.34" minScale="1e+08" maxScale="0">
  <pipe>
    <rasterrenderer opacity="1" type="singlebandpseudocolor" band="1">
      <rasterTransparency/>
      <minMaxOrigin>MinMax</minMaxOrigin>
      <colorramp type="gradient" name="source">
        <prop k="color1" v="165,0,38,255"/>
        <prop k="color2" v="0,104,55,255"/>
        <prop k="discrete" v="0"/>
        <prop k="stops" v="-50;215,48,39,255:0;255,255,191,255:50;166,217,106,255"/>
      </colorramp>
      <rastershader classificationMethod="Continuous">
        <item value="-100" label="Novel (Extrapolation)" color="#a50026"/>
        <item value="-50" label="Low Similarity" color="#d73027"/>
        <item value="0" label="Boundary" color="#ffffbf"/>
        <item value="50" label="Moderate Similarity" color="#a6d96a"/>
        <item value="100" label="High Similarity" color="#006837"/>
      </rastershader>
    </rasterrenderer>
  </pipe>
</qgis>"##
}

/// Save QML files to the output directory.
pub fn save_qml_files(output_dir: &str) -> Result<Vec<String>, String> {
    use std::fs;

    fs::create_dir_all(output_dir).map_err(|e| format!("Cannot create dir: {e}"))?;

    let files = vec![
        ("suitability.qml", suitability_qml()),
        ("uncertainty.qml", uncertainty_qml()),
        ("mess_exdet.qml", mess_qml()),
    ];

    let mut paths = Vec::new();
    for (name, content) in files {
        let path = format!("{}/{}", output_dir, name);
        fs::write(&path, content).map_err(|e| format!("Write error: {e}"))?;
        paths.push(path);
    }

    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::odmap;

    fn mock_report_data() -> ReportData {
        ReportData {
            odmap: odmap::new_audit("Tuta absoluta", "2026-06-01T12:00:00Z"),
            models: vec![
                ModelSummary {
                    model_name: "GLM".to_string(),
                    mean_auc: 0.85,
                    mean_tss: 0.6,
                    mean_kappa: 0.5,
                    n_folds: 5,
                    variable_importance: vec![
                        ("bio1".to_string(), 0.35),
                        ("bio12".to_string(), 0.25),
                        ("bio4".to_string(), 0.20),
                    ],
                },
                ModelSummary {
                    model_name: "RF".to_string(),
                    mean_auc: 0.90,
                    mean_tss: 0.7,
                    mean_kappa: 0.6,
                    n_folds: 5,
                    variable_importance: vec![],
                },
            ],
            scenarios: vec![ScenarioSummary {
                scenario: "SSP245".to_string(),
                time_period: "2041-2060".to_string(),
                mean_suitable_area_km2: 1500000.0,
                change_from_current_pct: -12.5,
                centroid_shift_km: 150.0,
            }],
            generated_at: "2026-06-01T12:00:00Z".to_string(),
        }
    }

    #[test]
    fn test_generate_html() {
        let data = mock_report_data();
        let config = ReportConfig::default();
        let html = generate_html(&data, &config).unwrap();
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("Tuta absoluta"));
        assert!(html.contains("0.85"));
        assert!(html.contains("SSP245"));
        assert!(html.contains("bio1"));
    }

    #[test]
    fn test_generate_markdown() {
        let data = mock_report_data();
        let config = ReportConfig::default();
        let md = generate_markdown(&data, &config).unwrap();
        assert!(md.contains("# "));
        assert!(md.contains("Tuta absoluta"));
        assert!(md.contains("| GLM |"));
        assert!(md.contains("| RF |"));
        assert!(md.contains("SSP245"));
    }

    #[test]
    fn test_generate_csv() {
        let data = mock_report_data();
        let csv = generate_csv(&data).unwrap();
        assert!(csv.contains("section,parameter,value"));
        assert!(csv.contains("O,species,Tuta absoluta"));
        assert!(csv.contains("M,GLM_auc,0.8500"));
        assert!(csv.contains("P,SSP245_area_km2,1500000"));
    }

    #[test]
    fn test_generate_json() {
        let data = mock_report_data();
        let json = serde_json::to_string_pretty(&data).unwrap();
        assert!(json.contains("Tuta absoluta"));
        assert!(json.contains("GLM"));
        assert!(json.contains("SSP245"));
    }

    #[test]
    fn test_suitability_qml() {
        let qml = suitability_qml();
        assert!(qml.contains("singlebandpseudocolor"));
        assert!(qml.contains("Unsuitable"));
        assert!(qml.contains("Highly Suitable"));
    }

    #[test]
    fn test_uncertainty_qml() {
        let qml = uncertainty_qml();
        assert!(qml.contains("Uncertainty"));
    }

    #[test]
    fn test_mess_qml() {
        let qml = mess_qml();
        assert!(qml.contains("Novel"));
        assert!(qml.contains("Extrapolation"));
        assert!(qml.contains("High Similarity"));
    }

    #[test]
    fn test_save_qml_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = save_qml_files(dir.path().to_str().unwrap()).unwrap();
        assert_eq!(paths.len(), 3);
        for path in &paths {
            assert!(std::path::Path::new(path).exists());
        }
    }
}
