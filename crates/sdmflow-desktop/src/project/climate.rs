//! Descriptive variance over a complete declared cross, with one prediction per combination.
use super::*;
use serde_json::Value;

mod components;
mod raster;

const MAX_GROUPS: usize = 8;
const MAX_GCM: usize = 16;
const MAX_SDM: usize = 14;
const MAX_MEMBERS: usize = 64;
const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_CELLS: u64 = 50_000_000;
const MAX_INPUTS: u64 = 300_000_000;
const NODATA: f32 = -9999.;
const OUTPUTS: [&str; 9] = [
    "mean",
    "total_variance",
    "gcm_variance",
    "sdm_variance",
    "interaction_variance",
    "gcm_share",
    "sdm_share",
    "interaction_share",
    "zero_variance",
];
const COLUMNS: [&str; 19] = [
    "directory",
    "name",
    "period",
    "pathway",
    "n_gcm",
    "n_sdm",
    "common_cells",
    "area_km2",
    "zero_variance_cells",
    "mean",
    "total_variance",
    "gcm_variance",
    "sdm_variance",
    "interaction_variance",
    "gcm_share",
    "sdm_share",
    "interaction_share",
    "status",
    "max_closure_error",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ClimateGroup {
    pub name: String,
    pub period: String,
    pub pathway: String,
    #[serde(deserialize_with = "unique_gcms")]
    pub scenarios: BTreeMap<String, String>,
    pub models: Vec<String>,
}

fn unique_gcms<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, String>, D::Error> {
    struct Gcms;
    impl<'de> serde::de::Visitor<'de> for Gcms {
        type Value = BTreeMap<String, String>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("气候模式名称与投影情景的对应表")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut result = BTreeMap::new();
            while let Some((name, scene)) = map.next_entry::<String, String>()? {
                if result.insert(name, scene).is_some() {
                    return Err(serde::de::Error::custom("SDMFLOW_CLIMATE_DUPLICATE_GCM"));
                }
            }
            Ok(result)
        }
    }
    d.deserialize_map(Gcms)
}

fn label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.trim() == value
        && !value.chars().any(char::is_control)
        && !value.starts_with(['=', '+', '-', '@'])
}

fn validate_group(p: &Project, g: &ClimateGroup) -> Result<()> {
    let (ng, ns) = (g.scenarios.len(), g.models.len());
    if !(2..=MAX_GCM).contains(&ng) || !(2..=MAX_SDM).contains(&ns) || ng * ns > MAX_MEMBERS {
        return Err(
            "SDMFLOW_CLIMATE_COUNT: 每组需 2 至 16 个气候模式、2 至 14 个单模型，组合最多 64 个"
                .into(),
        );
    }
    if !label(&g.period) || !label(&g.pathway) {
        return Err("SDMFLOW_CLIMATE_METADATA: 必须声明同一时期及气候路径".into());
    }
    if g.models.iter().collect::<HashSet<_>>().len() != ns
        || g.models.iter().any(|m| !p.models.contains(m))
    {
        return Err("SDMFLOW_CLIMATE_MODEL: 请使用不重复且本次实际训练的单模型".into());
    }
    let mut gcms = HashSet::new();
    let mut scenes = HashSet::new();
    for (gcm, scene) in &g.scenarios {
        if !label(gcm) || !gcms.insert(gcm.to_uppercase()) || !scenes.insert(scene.to_uppercase()) {
            return Err(
                "SDMFLOW_CLIMATE_DUPLICATE_GCM: 模式名称须非空，模式和情景须一一对应".into(),
            );
        }
        let files = p
            .scenarios
            .get(scene)
            .ok_or_else(|| format!("SDMFLOW_CLIMATE_SCENARIO: {scene} 不存在"))?;
        if files.is_empty() || table::csv(files) {
            return Err(format!("SDMFLOW_CLIMATE_SCENARIO: {scene} 必须使用栅格环境变量").into());
        }
    }
    Ok(())
}

pub(super) fn validate(p: &Project) -> Result<()> {
    if p.climate_groups.is_empty() {
        return Ok(());
    }
    if p.factor()
        || p.cv_repetitions != 1
        || p.pa_repetitions != 1
        || !p.prediction_stacks.is_empty()
    {
        return Err("SDMFLOW_CLIMATE_SCOPE: 仅支持单次训练的二元或数值响应及环境栅格投影".into());
    }
    if p.climate_groups.len() > MAX_GROUPS {
        return Err("SDMFLOW_CLIMATE_LIMIT: 最多比较 8 组".into());
    }
    let mut names = HashSet::new();
    for g in &p.climate_groups {
        if !label(&g.name)
            || g.name.contains(['/', '\\'])
            || matches!(g.name.as_str(), "." | "..")
            || !names.insert(g.name.to_uppercase())
        {
            return Err("SDMFLOW_CLIMATE_GROUP: 比较组名称为空、重复或包含路径".into());
        }
        validate_group(p, g)?;
    }
    Ok(())
}

fn summary(dir: &str, g: &ClimateGroup, s: &components::Summary) -> Result<Value> {
    let values = s.averages()?;
    let mut item = json!({
        "directory":dir,"path":format!("uncertainty/{dir}"),"name":g.name,
        "metadata_source":"user_declared","period":g.period,"pathway":g.pathway,
        "scenarios":g.scenarios,"models":g.models,"n_gcm":g.scenarios.len(),"n_sdm":g.models.len(),
        "common_cells":s.common,"area_km2":s.area,"zero_variance_cells":s.zeros,
        "max_closure_error":s.max_error,"max_float32_closure_error":s.stored_error,
        "status":if s.common==s.zeros{"zero_variance"}else{"ok"},"outputs":OUTPUTS
    });
    for (name, value) in OUTPUTS.iter().zip(values) {
        item[*name] = json!(value);
    }
    for i in 0..3 {
        item[OUTPUTS[i + 5]] = json!((values[1] > 0.).then(|| (values[i + 2] / values[1]).min(1.)));
    }
    Ok(item)
}

fn field(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => diagnostics::csv_text(s),
        _ => v.to_string(),
    }
}

pub(super) fn publish(p: &Project, stage: &Path, progress: &Progress) -> Result<()> {
    if p.climate_groups.is_empty() {
        return Ok(());
    }
    let root = stage.join("uncertainty");
    fs::create_dir(&root)?;
    let mut csv = csv::Writer::from_path(root.join("components.csv"))?;
    csv.write_record(COLUMNS)?;
    let mut groups = Vec::new();
    let mut budget = raster::Budget::default();
    for (i, g) in p.climate_groups.iter().enumerate() {
        progress.step(format!("气候模式与物种分布模型方差分解  {}", g.name))?;
        let dir = format!("G{:03}", i + 1);
        let stats = budget.write(stage, &root.join(&dir), g, progress)?;
        let row = summary(&dir, g, &stats)?;
        csv.write_record(COLUMNS.iter().map(|k| field(&row[*k])))?;
        groups.push(row);
    }
    csv.flush()?;
    let report = json!({
        "version":1,"method":"balanced_crossed_population_variance",
        "metadata_source":"user_declared","source":"single_model_full_refit_projection",
        "response":p.response,"groups":groups,"columns":COLUMNS,"summary":"components.csv",
        "sphere_radius_km":6371.0088,"shares":"ratio_of_area_weighted_variances",
        "closure_relative_tolerance":components::TOL,"float32_relative_tolerance":components::OUTPUT_TOL,
        "limits":{"groups":MAX_GROUPS,"gcm":MAX_GCM,"sdm":MAX_SDM,"members_per_group":MAX_MEMBERS,
            "total_group_cells":MAX_CELLS,"input_values":MAX_INPUTS,"row_bytes":MAX_BYTES},
        "observed":{"total_group_cells":budget.cells,"input_values":budget.inputs},
        "note":"时期、路径和气候模式均由用户声明，软件不核实气候文件的科学元数据。每个交叉组合等权，只在全部成员共同有效的像元上按总体分母计算方差。汇总按球面面积加权，份额为加权分量与加权总方差之比。总方差为零时份额无定义。交互项不是独立误差项。仅描述所选模式的差异，不作因果或显著性推断。"
    });
    fs::write(root.join("index.json"), serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}
