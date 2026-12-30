//! Spatial tools use the same authenticated, read-only input namespace as jobs.
use crate::{
    App,
    downloads::attachment,
    error::{Fault, Result, blocking},
    maps::png_uri,
    storage::{Store, id, key, write_json},
};
use axum::{
    Json,
    extract::{Query, State},
    response::Response,
};
use sdmflow_desktop::{
    geography,
    project::{Progress, Project},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    project: Project,
    #[serde(default)]
    options: Value,
    width: Option<usize>,
    height: Option<usize>,
}

enum Action {
    Range,
    Area,
    Landscape,
}

pub async fn range(State(s): State<App>, Json(q): Json<Request>) -> Result<Json<Value>> {
    process(s, q, Action::Range).await
}
pub async fn area(State(s): State<App>, Json(q): Json<Request>) -> Result<Json<Value>> {
    process(s, q, Action::Area).await
}
pub async fn landscape(State(s): State<App>, Json(q): Json<Request>) -> Result<Json<Value>> {
    process(s, q, Action::Landscape).await
}
async fn process(s: App, mut q: Request, action: Action) -> Result<Json<Value>> {
    let guard = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    blocking(move || {
        let _guard = guard;
        let p = &mut q.project;
        p.evaluation = None;
        p.scenarios.clear();
        p.priority_masks.clear();
        p.bias_layer = None;
        p.prediction_stacks.clear();
        let local = s.store.local(p, false)?;
        let progress = Progress::default();
        let out = match action {
            Action::Area => derive(&s.store, &q, &local, &progress)?,
            Action::Range => geography::spatial_range(&local, &q.options, &progress)?,
            Action::Landscape => {
                let (w, h) = (q.width.unwrap_or(850), q.height.unwrap_or(480));
                let mut frame = geography::landscape(&local, w, h, &progress)?;
                frame.meta["image"] = png_uri(w, h, &frame.pixels)?.into();
                frame.meta
            }
        };
        Ok(Json(out))
    })
    .await
}

fn sha(path: &Path) -> Result<String> {
    let mut state = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut state)?;
    Ok(format!("{:x}", state.finalize()))
}
fn sources(p: &Project) -> impl Iterator<Item = &Path> {
    std::iter::once(&p.observations)
        .chain(&p.layers)
        .chain(&p.mask)
        .chain(&p.template)
        .filter(|v| !v.as_os_str().is_empty())
        .map(|v| v.as_path())
}
fn fingerprints(p: &Project, local: &Project) -> Result<BTreeMap<String, String>> {
    sources(p)
        .zip(sources(local))
        .map(|(name, file)| Ok((name.to_string_lossy().into_owned(), sha(file)?)))
        .collect()
}

fn derive(store: &Store, q: &Request, local: &Project, progress: &Progress) -> Result<Value> {
    let batch = id();
    let stage = tempfile::tempdir_in(store.root.join("temporary"))?;
    let before = fingerprints(&q.project, local)?;
    let mut meta =
        geography::accessible_area(local, &q.options, &stage.path().join("area.tif"), progress)?;
    if before != fingerprints(&q.project, local)? {
        return Err(Fault::conflict("可达区计算期间输入发生变化，请重新生成"));
    }
    let mut outputs = BTreeMap::new();
    let files = meta["files"].as_object_mut().ok_or_else(Fault::missing)?;
    for value in files.values_mut() {
        if let Some(name) = value.as_str() {
            let logical = format!("derived/{batch}/{name}");
            outputs.insert(logical.clone(), sha(&stage.path().join(name))?);
            *value = logical.into();
        }
    }
    files.insert(
        "provenance".into(),
        format!("derived/{batch}/provenance.json").into(),
    );
    let p = &q.project;
    let record = json!({"version":crate::VERSION,"options":q.options,
        "inputs":{"observations":p.observations,"layers":p.layers,"mask":p.mask,
            "template":p.template,"alignment":p.alignment,"categorical":p.categorical,"response":p.response},
        "input_sha256":before,"output_sha256":outputs,"result":meta});
    write_json(&stage.path().join("provenance.json"), &record)?;
    let dest = store.root.join("derived").join(&batch);
    fs::rename(stage.path(), dest)?;
    Ok(meta)
}

#[derive(Deserialize)]
pub struct Download {
    path: String,
}
fn filename(path: &str) -> Result<&str> {
    let mut parts = path.split('/');
    if parts.next() != Some("derived") {
        return Err(Fault::missing());
    }
    key(parts.next().ok_or_else(Fault::missing)?)?;
    let name = parts.next().ok_or_else(Fault::missing)?;
    if parts.next().is_some()
        || !matches!(
            name,
            "area.tif" | "accepted.csv" | "excluded.csv" | "area.geojson" | "provenance.json"
        )
    {
        return Err(Fault::missing());
    }
    Ok(name)
}
pub async fn download(State(s): State<App>, Query(q): Query<Download>) -> Result<Response> {
    let name = filename(&q.path)?;
    let path = s.store.input(&q.path)?;
    let file = tokio::fs::File::open(path).await?;
    Ok(attachment(file, "application/octet-stream", name))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn download_requires_exact_derived_path() {
        for s in [
            "data/abc/area.tif",
            "derived/../access-token",
            "derived/abc/a/accepted.csv",
            "derived/abc/project.json",
            "derived//area.tif",
        ] {
            assert!(filename(s).is_err(), "{s}");
        }
        assert_eq!(
            filename("derived/123/provenance.json").unwrap(),
            "provenance.json"
        );
    }
}
