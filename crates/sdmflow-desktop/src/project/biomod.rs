//! Standalone biomod2 diagnostics. A diagnostic never dispatches a model fit.
use super::*;
use sdmflow_engine::biomod_stats::{self as stats, Operation, Request, Threshold};
use serde_json::Value;
mod range;
mod scores;
mod sre;
use range::Basis;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum Options {
    Statistics {
        #[serde(default)]
        observed: String,
        #[serde(default)]
        predicted: String,
        #[serde(default)]
        settings: Box<Request>,
    },
    Range {
        basis: Basis,
        #[serde(default)]
        current: Vec<String>,
        #[serde(default)]
        future: Vec<String>,
        #[serde(default)]
        threshold: Option<f64>,
    },
    Sample {
        observed: String,
        ratio: f64,
    },
    Sre {
        #[serde(default)]
        observed: String,
    },
}
fn number(value: &str) -> Result<Option<f64>> {
    if value.is_empty() || value.eq_ignore_ascii_case("NA") || value.eq_ignore_ascii_case("NaN") {
        return Ok(None);
    }
    match value.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(Some(v)),
        _ => Err("SDMFLOW_BM_VALUE: 需要有限数值或 NA".into()),
    }
}
fn index(header: &csv::StringRecord, column: &str) -> Result<usize> {
    if column.is_empty()
        || column.chars().any(char::is_control)
        || column.starts_with(['=', '+', '-', '@'])
    {
        return Err("SDMFLOW_BM_COLUMN: 列名为空或包含无效字符".into());
    }
    Ok(table::columns(&[column.to_owned()], header)?[0])
}

fn input(file: &Path) -> Result<csv::Reader<File>> {
    if !table::csv(&[file.into()]) || file.metadata()?.len() > 128 * 1024 * 1024 {
        return Err("SDMFLOW_BM_CSV: 需要 128 MiB 以内的 CSV".into());
    }
    Ok(csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(file)?)
}
fn check_row(i: usize, progress: &Progress) -> Result<()> {
    if i >= stats::MAX_ROWS {
        return Err("SDMFLOW_BM_ROWS: 输入超过 250000 条".into());
    }
    if i.is_multiple_of(512) {
        progress.check()?
    }
    Ok(())
}
fn save(dir: &Path, name: &str, value: &impl Serialize) -> Result<()> {
    fs::write(dir.join(name), serde_json::to_vec_pretty(value)?)?;
    Ok(())
}
fn source_hashes(p: &Project) -> Result<BTreeMap<PathBuf, String>> {
    fitting_files(p)
        .chain(p.scenarios.values().flatten())
        .filter(|f| !f.as_os_str().is_empty())
        .map(|f| Ok((f.clone(), checksum(f)?)))
        .collect()
}
pub fn run(p: &Project, out: &Path, progress: &Progress) -> Result<()> {
    progress.step("biomod2 · 核查分析输入")?;
    if out.try_exists()? {
        return Err("SDMFLOW_OUTPUT_EXISTS".into());
    }
    if p.layers.len() > 64
        || p.scenarios.len() > 64
        || p.scenarios.values().any(|v| v.is_empty() || v.len() > 64)
    {
        return Err("SDMFLOW_BM_INPUTS: 最多 64 个情景，每组 1 至 64 层".into());
    }
    if p.scenarios
        .keys()
        .map(|s| s.to_lowercase())
        .collect::<HashSet<_>>()
        .len()
        != p.scenarios.len()
    {
        return Err("SDMFLOW_DUPLICATE_SCENARIO".into());
    }
    for scene in p.scenarios.keys() {
        validate_scenario_name(scene)?
    }
    let config = p
        .biomod
        .as_ref()
        .ok_or("SDMFLOW_BM_OPTIONS: 请先指定分析方法")?;
    let hashes = source_hashes(p)?;
    let temp = tempfile::Builder::new()
        .prefix(".partial-bm-")
        .tempdir_in(out.parent().ok_or("SDMFLOW_OUTPUT_PATH")?)?;
    let stage = temp.path();
    let mut report = match config {
        Options::Statistics {
            observed,
            predicted,
            settings,
        } => scores::run(p, stage, progress, settings, observed, predicted)?,
        Options::Sample { observed, ratio } => {
            scores::sample(p, stage, progress, observed, *ratio)?
        }
        Options::Range {
            basis,
            current,
            future,
            threshold,
        } => range::run(p, stage, progress, *basis, current, future, *threshold)?,
        Options::Sre { observed } => sre::run(p, stage, progress, observed)?,
    };
    if source_hashes(p)? != hashes {
        return Err("SDMFLOW_INPUT_CHANGED".into());
    }
    report["schema"] = json!(1);
    save(stage, "biomod.json", &report)?;
    save(stage, "project.json", p)?;
    save(
        stage,
        "audit.json",
        &json!({"kind":"biomod","status":"complete","reference":"biomod2 4.3-4-9",
        "input_sha256":hashes,"operation":report["operation"],"n_observations":report["n_input"],
        "n_presences":report["occurrences"],"project_sha256":checksum(&stage.join("project.json"))?}),
    )?;
    archive::seal(stage, "audit.json", progress)?;
    progress.check()?;
    fs::rename(stage, out)?;
    Ok(())
}
