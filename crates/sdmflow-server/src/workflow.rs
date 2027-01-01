//! Read-only exports from sealed runs. The client chooses a stage, never a list of paths.
use crate::{
    App, VERSION,
    downloads::attachment,
    error::{Fault, Result, blocking},
    storage::{key, resolve},
};
use axum::{
    Json,
    extract::{Path as Id, Query, State},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const STAGES: [(&str, &str); 8] = [
    ("sampling", "采样与环境筛选"),
    ("spatial", "分块与验证分折"),
    ("screening", "变量筛选"),
    ("selection", "参数搜索与候选"),
    ("models", "模型与归档"),
    ("assessment", "评价与诊断"),
    ("maps", "预测与变化"),
    ("reports", "报告与复现"),
];
const MAX_METADATA: u64 = 64 * 1024 * 1024;
fn invalid() -> Fault {
    Fault::model("SDMFLOW_STAGE_INTEGRITY: 结果清单或文件校验失败，未导出")
}
fn metadata(path: &Path) -> Result<Vec<u8>> {
    let stat = path.symlink_metadata()?;
    if !stat.is_file() || stat.len() > MAX_METADATA {
        return Err(invalid());
    }
    Ok(fs::read(path)?)
}
fn category(path: &str) -> &'static str {
    let file = path.rsplit('/').next().unwrap_or(path);
    if path.starts_with("models/ENM") || file == "coefficients.csv" {
        return "models";
    }
    if matches!(file, "environment.csv" | "groups.csv") {
        return "sampling";
    }
    if matches!(file, "results.csv" | "results_partitions.csv") {
        return "selection";
    }
    if file == "rmm.json" {
        return "reports";
    }
    if path.contains("folds/selection/") || file.starts_with("inner_") || file.starts_with("tuning")
    {
        return "selection";
    }
    if file.starts_with("variable_selection")
        || file.starts_with("predictor")
        || file.starts_with("correlation")
        || file.starts_with("vif")
    {
        return "screening";
    }
    if file.starts_with("cv_")
        || file.starts_with("calibration")
        || file.starts_with("buffer_")
        || file.starts_with("spatial_")
    {
        return "spatial";
    }
    if file.starts_with("environment_bins")
        || file.starts_with("bias.")
        || file.starts_with("background")
        || file.starts_with("dropped")
        || file.starts_with("excluded")
        || file.starts_with("pseudo_absence")
        || matches!(
            file,
            "samples.csv" | "evaluation.csv" | "preparation.json" | "records.csv" | "pa.csv"
        )
    {
        return "sampling";
    }
    if matches!(
        file,
        "models.json" | "catalog.json" | "members.json" | "fitted_models.csv"
    ) || file.starts_with("ensemble_policy")
    {
        return "models";
    }
    if path.contains("projection/")
        || path.contains("uncertainty/")
        || file.ends_with(".tif")
        || matches!(file, "layers.json" | "range.json" | "projection.json")
        || (file == "predictions.csv" && !path.contains("folds/"))
    {
        return "maps";
    }
    if file.ends_with(".md")
        || file.ends_with(".html")
        || matches!(
            file,
            "ODMAP.csv" | "reproduce.R" | "project.json" | "audit.json" | "artifacts.json"
        )
    {
        return "reports";
    }
    "assessment"
}

pub(crate) struct RunFiles<'a> {
    pub root: &'a Path,
    pub digests: BTreeMap<String, String>,
    seal: String,
}
impl<'a> RunFiles<'a> {
    pub fn open(root: &'a Path) -> Result<Self> {
        let bytes = metadata(&root.join("artifacts.json"))?;
        let seal = format!("{:x}", Sha256::digest(&bytes));
        let file = [
            "batch-audit.json",
            "validation.json",
            "preparation.json",
            "assembly.json",
            "forecast.json",
            "projection.json",
            "audit.json",
        ]
        .into_iter()
        .find(|name| root.join(name).is_file())
        .ok_or_else(invalid)?;
        let audit: Value = serde_json::from_slice(&metadata(&root.join(file))?)?;
        if audit["artifacts_sha256"] != seal {
            return Err(invalid());
        }
        let digests: BTreeMap<String, String> = serde_json::from_slice(&bytes)?;
        if digests.len() > 200_000 {
            return Err(Fault::model("SDMFLOW_STAGE_LIMIT"));
        }
        Ok(Self {
            root,
            digests,
            seal,
        })
    }
    pub fn document(&self, name: &str) -> Result<Value> {
        let expect = self.digests.get(name).ok_or_else(invalid)?;
        let data = metadata(&resolve(self.root, name)?)?;
        if &format!("{:x}", Sha256::digest(&data)) != expect {
            return Err(invalid());
        }
        Ok(serde_json::from_slice(&data)?)
    }
    fn stages(&self) -> Result<Value> {
        let mut counts: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
        for path in self.digests.keys() {
            let status = resolve(self.root, path)?.symlink_metadata()?;
            if !status.is_file() {
                return Err(invalid());
            }
            let (n, bytes) = counts.entry(category(path)).or_default();
            *n += 1;
            *bytes = bytes.saturating_add(status.len());
        }
        let list = STAGES
            .iter()
            .filter_map(|(id, name)| {
                let &(files, bytes) = counts.get(id)?;
                Some(json!({"id":id,"name":name,"files":files,"bytes":bytes}))
            })
            .collect::<Vec<_>>();
        Ok(json!({"stages":list,"artifacts_sha256":self.seal}))
    }
}

struct Package {
    file: ZipWriter<fs::File>,
    members: Vec<Value>,
}
impl Package {
    fn new(temp: &Path) -> Result<Self> {
        Ok(Self {
            file: ZipWriter::new(tempfile::tempfile_in(temp)?),
            members: Vec::new(),
        })
    }
    fn start(&mut self, name: &str, bytes: u64) -> Result<()> {
        let options = SimpleFileOptions::default()
            .large_file(bytes >= u32::MAX as u64)
            .compression_method(CompressionMethod::Stored);
        self.file.start_file(name, options).map_err(Fault::internal)
    }
    fn append(&mut self, root: &Path, name: &str, expected: Option<&str>) -> Result<()> {
        if name == "stage-manifest.json" {
            return Err(invalid());
        }
        let mut src = fs::File::open(resolve(root, name)?)?;
        let info = src.metadata()?;
        if !info.is_file() {
            return Err(invalid());
        }
        self.start(name, info.len())?;
        let mut hash = Sha256::new();
        let mut buf = [0_u8; 65536];
        let mut written = 0;
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            self.file.write_all(&buf[..n])?;
            written += n as u64;
        }
        let sum = format!("{:x}", hash.finalize());
        if info.len() != written || expected.is_some_and(|want| want != sum) {
            return Err(invalid());
        }
        self.members
            .push(json!({"path":name,"bytes":written,"sha256":sum}));
        Ok(())
    }
    fn finish(mut self, mut manifest: Value) -> Result<fs::File> {
        if self.members.is_empty() {
            return Err(Fault::missing());
        }
        manifest["files"] = json!(self.members);
        manifest["export_version"] = json!(VERSION);
        manifest["schema"] = json!(1);
        let bytes = serde_json::to_vec_pretty(&manifest)?;
        self.start("stage-manifest.json", bytes.len() as u64)?;
        self.file.write_all(&bytes)?;
        let mut file = self.file.finish().map_err(Fault::internal)?;
        file.rewind()?;
        Ok(file)
    }
}

pub(crate) fn stage_file(
    run: &RunFiles<'_>,
    temp: &Path,
    stage: &str,
    id: &str,
) -> Result<fs::File> {
    if !STAGES.iter().any(|x| x.0 == stage) {
        return Err(Fault::missing());
    }
    let mut pack = Package::new(temp)?;
    for (path, sha) in &run.digests {
        if category(path) == stage {
            pack.append(run.root, path, Some(sha))?
        }
    }
    pack.finish(json!({"run":id,"stage":stage,"artifacts_sha256":run.seal}))
}
pub async fn list(State(s): State<App>, Id(id): Id<String>) -> Result<Json<Value>> {
    s.queue.completed(&id)?;
    let root = s.store.result(&id)?;
    let guard = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    blocking(move || {
        let _permit = guard;
        Ok(Json(RunFiles::open(&root)?.stages()?))
    })
    .await
}
fn reply(file: fs::File, name: &str) -> Response {
    attachment(tokio::fs::File::from_std(file), "application/zip", name)
}
pub async fn stage(
    State(s): State<App>,
    Id((id, stage)): Id<(String, String)>,
) -> Result<Response> {
    s.queue.completed(&id)?;
    let root = s.store.result(&id)?;
    let guard = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    let name = format!("sdmflow-{}-{}.zip", key(&id)?, key(&stage)?);
    let file = blocking(move || {
        let _permit = guard;
        stage_file(
            &RunFiles::open(&root)?,
            &s.store.root.join("temporary"),
            &stage,
            &id,
        )
    })
    .await?;
    Ok(reply(file, &name))
}
#[derive(Deserialize)]
pub struct Area {
    path: String,
}
fn area_package(store: &crate::Store, logical: &str) -> Result<fs::File> {
    let batch = logical
        .strip_prefix("derived/")
        .and_then(|x| x.strip_suffix("/area.tif"))
        .ok_or_else(Fault::missing)?;
    let prefix = format!("derived/{}", key(batch)?);
    let dir = store.input(&prefix)?;
    let doc: Value = serde_json::from_slice(&metadata(&resolve(&dir, "provenance.json")?)?)?;
    let sums = doc["output_sha256"].as_object().ok_or_else(invalid)?;
    let mut pack = Package::new(&store.root.join("temporary"))?;
    for name in ["area.tif", "accepted.csv", "excluded.csv", "area.geojson"] {
        let hash = sums
            .get(&format!("{prefix}/{name}"))
            .and_then(Value::as_str);
        if name == "area.geojson" && hash.is_none() {
            continue;
        }
        pack.append(&dir, name, Some(hash.ok_or_else(invalid)?))?;
    }
    pack.append(&dir, "provenance.json", None)?;
    pack.finish(json!({"stage":"area","batch":batch,"source":logical}))
}
pub async fn area(State(s): State<App>, Query(q): Query<Area>) -> Result<Response> {
    let guard = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    let file = blocking(move || {
        let _permit = guard;
        area_package(&s.store, &q.path)
    })
    .await?;
    Ok(reply(file, "sdmflow-area.zip"))
}
