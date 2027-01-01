//! 投影计划共用训练期标定值。显式配对与旧版自动对照分别记录。
use super::*;
use serde_json::Value;
pub(super) mod available;
mod batch;
pub(super) mod ranges;
pub(super) use batch::finish_forecast;
pub(super) use ranges::describe;
pub(crate) use ranges::grid;
pub(super) mod contrast;
mod scaled;
mod thresholds;
pub use batch::{project_batch, projection_catalog, projection_response};
pub const PROJECTION_METRICS: &[&str] = &[
    "TSS", "KAPPA", "AUCroc", "AUCprg", "BOYCE", "POD", "SR", "POFD", "FAR", "ACCURACY", "BIAS",
    "CSI", "ETS", "OR", "ORSS", "MPA",
];
type Inputs = BTreeMap<String, Vec<PathBuf>>;
impl Project {
    pub fn load_projection(file: &Path) -> Result<Self> {
        let mut p = Self::load_assembly(file)?;
        let absolute = std::path::absolute(file)?;
        let base = absolute.parent().ok_or("SDMFLOW_PROJECT_PATH")?;
        for f in p
            .layers
            .iter_mut()
            .chain(p.scenarios.values_mut().flatten())
            .chain(p.prediction_stacks.values_mut().flatten())
        {
            if f.is_relative() {
                *f = base.join(&*f)
            }
        }
        Ok(p)
    }
}
fn unique<T: std::hash::Hash + Eq>(v: &[T]) -> bool {
    v.iter().collect::<HashSet<_>>().len() == v.len()
}
fn validate_names(inputs: &Inputs) -> Result<()> {
    let mut seen = HashSet::new();
    if inputs.len() > 65 || inputs.keys().filter(|k| *k != "current").count() > 64 {
        return Err("SDMFLOW_SCENARIO_LIMIT".into());
    }
    for (k, paths) in inputs {
        if k != "current" {
            validate_scenario_name(k)?;
        }
        if paths.is_empty() || !seen.insert(k.to_uppercase()) {
            return Err(format!("SDMFLOW_SCENARIO_NAME: {k} 重复或没有输入").into());
        }
    }
    Ok(())
}
pub(super) fn validate_options(p: &Project) -> Result<()> {
    scaled::validate(p)?;
    for list in [&p.binary_metrics, &p.filter_metrics] {
        if !unique(list)
            || list
                .iter()
                .any(|v| !PROJECTION_METRICS.contains(&v.as_str()))
            || (!list.is_empty() && !p.binary())
        {
            return Err(
                "SDMFLOW_PROJECTION_METRIC: 二值与过滤只支持二元响应和不重复的有效指标".into(),
            );
        }
    }
    if p.range_pairs.len() > 256
        || !unique(&p.range_pairs)
        || (!p.range_pairs.is_empty() && p.response == "multiclass")
        || p.range_pairs.iter().any(|[a, b]| a == b)
    {
        return Err(
            "SDMFLOW_RANGE_PAIR: 配对必须是不同情景，且不可重复，无序多分类不支持数值升降比较"
                .into(),
        );
    }
    if p.projection_members.len() > 128 || !unique(&p.projection_members) {
        return Err("SDMFLOW_PROJECTION_MEMBERS".into());
    }
    validate_names(&p.prediction_stacks)?;
    Ok(())
}
fn check_pairs(p: &Project, inputs: &Inputs) -> Result<()> {
    for key in p.range_pairs.iter().flatten() {
        if !inputs
            .get(key)
            .is_some_and(|files| !files.is_empty() && !table::csv(files))
        {
            return Err(format!("SDMFLOW_RANGE_PAIR: {key} 不存在或没有空间栅格").into());
        }
    }
    Ok(())
}
pub(super) fn preflight(p: &Project) -> Result<()> {
    let mut files = p.scenarios.clone();
    validate_names(&files)?;
    let names = if p.layers.is_empty() {
        p.table_columns.clone()
    } else {
        p.layers
            .iter()
            .map(|v| {
                v.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    };
    if !table::csv(&p.layers) {
        for env in files.values() {
            sorted(env, &names, false)?;
        }
    }
    files.insert("current".into(), p.layers.clone());
    check_pairs(p, &files)
}
pub(super) fn sorted(paths: &[PathBuf], names: &[String], stack: bool) -> Result<Vec<PathBuf>> {
    if table::csv(paths) || paths.is_empty() {
        return Ok(paths.to_vec());
    }
    let mut map = BTreeMap::new();
    for f in paths {
        let k = f
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("SDMFLOW_LAYER_NAME")?;
        if map.insert(k, f).is_some() {
            return Err(format!("SDMFLOW_DUPLICATE_LAYER: {k}").into());
        }
    }
    if (!stack && paths.len() != names.len()) || paths.len() > 128 {
        return Err("SDMFLOW_PROJECTION_LAYER_COUNT".into());
    }
    names
        .iter()
        .map(|key| {
            map.get(key.as_str())
                .map(|v| (**v).clone())
                .ok_or_else(|| format!("SDMFLOW_MISSING_LAYER: {key}").into())
        })
        .collect()
}
fn save(path: &Path, v: &impl Serialize) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(v)?)?;
    Ok(())
}
pub(super) fn finish_training(
    p: &Project,
    b: &Bundle,
    dir: &Path,
    sources: Option<&[ensemble_review::Source]>,
    progress: &Progress,
) -> Result<()> {
    let t = thresholds::calibrate(dir, p, b, sources, progress)?;
    let mut inputs = p.scenarios.clone();
    inputs.insert("current".into(), p.layers.clone());
    finish(p, b, dir, &inputs, &t, progress)
}
pub(super) fn render_training(
    p: &Project,
    b: &Bundle,
    dir: &Path,
    progress: &Progress,
) -> Result<Preview> {
    let base = dir.join("current");
    let mut view = project(p, b, &p.layers, &base, None, progress)?;
    for (name, paths) in &p.scenarios {
        let paths = sorted(paths, &b.variables, false)?;
        let next = project(
            p,
            b,
            &paths,
            &dir.join(name),
            (p.range_pairs.is_empty() && !table::csv(&p.layers) && !p.layers.is_empty())
                .then_some(base.as_path()),
            progress,
        )?;
        if view.width == 0 && next.width > 0 {
            view = next;
        }
    }
    Ok(view)
}
fn finish(
    p: &Project,
    b: &Bundle,
    dir: &Path,
    inputs: &Inputs,
    t: &thresholds::Thresholds,
    progress: &Progress,
) -> Result<()> {
    let dest = dir.join("projection");
    fs::create_dir(&dest)?;
    check_pairs(p, inputs)?;
    save(&dest.join("thresholds.json"), t)?;
    let mut raster = vec![];
    let mut scenes = vec![];
    let (cols, missing) = thresholds::products(p, b, t);
    for name in inputs.keys() {
        progress.step(format!("投影输出与阈值  {name}"))?;
        let folder = dir.join(name);
        let grid = folder.join("layers.json").is_file();
        if grid {
            raster.push(name.clone());
            thresholds::apply_grid(&folder, &cols, progress)?;
        } else if !cols.is_empty() {
            thresholds::apply_csv(&folder, &cols, progress)?;
        }
        let outputs = ensemble_review::scene::add(&folder, p, b, grid, progress)?;
        scenes.push(json!({"name":name,"raster":grid,"primary":if !grid{"predictions.csv"}else if p.binary(){"probability.tif"}else if p.ensemble=="EMfreq"{"frequency.tif"}else{"prediction.tif"}}));
        if let Some(info) = scaled::write(&folder, p, b, grid, progress)? {
            scenes.last_mut().ok_or("SDMFLOW_SCENE_INDEX")?["scaled"] = info;
        }
        if let Some(info) = outputs {
            scenes.last_mut().ok_or("SDMFLOW_SCENE_INDEX")?["ensemble_outputs"] = info;
        }
    }
    contrast::write(dir, p, b, inputs, progress)?;
    let rows = ranges::compare(p, b, dir, &raster, &cols, progress)?;
    let index = json!({"schema":1,"response":p.response,"method":p.ensemble,"scenarios":scenes,"binary_metrics":p.binary_metrics,"filter_metrics":p.filter_metrics,
    "default_cutoff":p.binary().then_some(p.cutoff),"products":cols,"unavailable":missing,"ranges":rows,"comparison":if p.range_pairs.is_empty(){"automatic"}else{"explicit"}});
    ranges::index(&dest, &index)
}
pub(super) fn summary(dir: &Path, jobs: &[(String, String)]) -> Result<()> {
    let path = dir.join("projection");
    if !path.exists() {
        fs::create_dir(&path)?
    }
    let mut ranges = vec![];
    let mut children = vec![];
    for (name, sub) in jobs {
        let mut j = archive::json_file(&dir.join(sub).join("projection/index.json"))?;
        let rows = j["ranges"]
            .as_array_mut()
            .ok_or("SDMFLOW_PROJECTION_INDEX")?;
        for mut v in rows.drain(..) {
            v["job"] = json!(name);
            if let Some(f) = v["folder"].as_str() {
                v["folder"] = json!(format!("../{sub}/projection/{f}"));
            }
            ranges.push(v)
        }
        children.push(
            json!({"id":name,"path":sub,"unavailable":j["unavailable"],"scenarios":j["scenarios"]}),
        );
    }
    let mut summary = if path.join("index.json").is_file() {
        archive::json_file(&path.join("index.json"))?
    } else {
        json!({"schema":1,"ranges":[]})
    };
    summary["jobs"] = json!(children);
    summary["ranges"]
        .as_array_mut()
        .ok_or("SDMFLOW_PROJECTION_INDEX")?
        .extend(ranges);
    ranges::index(&path, &summary)
}
pub(super) fn children(dir: &Path, mut jobs: Vec<(String, String)>) -> Result<()> {
    let idx = dir.join("ensembles/index.json");
    if idx.is_file() {
        let doc = archive::json_file(&idx)?;
        for v in doc["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["active"] == true)
        {
            let rel = format!(
                "ensembles/{}",
                v["path"].as_str().ok_or("SDMFLOW_GROUP_PATH")?
            );
            jobs.push((rel.clone(), rel));
        }
    }
    if !jobs.is_empty() {
        summary(dir, &jobs)?
    }
    Ok(())
}

pub(super) fn check_stack(p: &Project, b: &Bundle, values: &[f64]) -> Result<()> {
    if values.iter().any(|&v| {
        v < 0. || (p.response == "relative" && v > 1.) || (p.factor() && v >= b.classes as f64)
    }) {
        return Err("SDMFLOW_STACK_DOMAIN: 预测栈含有超出响应范围或未训练的类别".into());
    }
    Ok(())
}
