//! Export result files or a portable copy without editing a sealed run.
use crate::{
    App,
    error::{Fault, Result, blocking},
    inputs::{Page, page},
    jobs::Kind,
    results::index,
    storage::resolve,
};
use axum::{
    Json,
    body::Body,
    extract::{Path as Id, Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use sdmflow_desktop::project;
use serde_json::Value;
use std::{
    fs,
    io::{self, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use tokio_util::io::ReaderStream;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fn output(s: &App, id: &str, name: &str) -> Result<PathBuf> {
    s.queue.completed(id)?;
    let path = resolve(&s.store.result(id)?, name)?;
    if !path.is_file() {
        return Err(Fault::missing());
    }
    Ok(path)
}
pub async fn table(
    State(s): State<App>,
    Id(id): Id<String>,
    Query(q): Query<Page>,
) -> Result<Json<Value>> {
    let path = output(&s, &id, &q.path)?;
    blocking(move || page(path, q)).await
}
pub(super) fn attachment(file: tokio::fs::File, kind: &'static str, filename: &str) -> Response {
    (
        [
            (header::CONTENT_TYPE, kind.to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        Body::from_stream(ReaderStream::new(file)),
    )
        .into_response()
}

pub async fn download(
    State(s): State<App>,
    Id(id): Id<String>,
    Query(q): Query<Page>,
) -> Result<Response> {
    let path = output(&s, &id, &q.path)?;
    let file = tokio::fs::File::open(&path).await?;
    let basename = path.file_name().unwrap_or_default().to_string_lossy();
    let name: String = basename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok(attachment(file, "application/octet-stream", &name))
}

fn bundle(root: &Path, temp: &Path) -> Result<fs::File> {
    let mut zip = ZipWriter::new(tempfile::tempfile_in(temp)?);
    for (name, len) in index(root)? {
        let mut src = fs::File::open(resolve(root, &name)?)?;
        let settings = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(len >= u32::MAX as u64);
        zip.start_file(&name, settings).map_err(Fault::internal)?;
        io::copy(&mut src, &mut zip)?;
    }
    let mut file = zip.finish().map_err(Fault::internal)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}
pub async fn archive(State(s): State<App>, Id(id): Id<String>) -> Result<Response> {
    s.queue.completed(&id)?;
    let folder = s.store.result(&id)?;
    let tmp = s.store.root.join("temporary");
    let guard = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    let file = blocking(move || {
        let _guard = guard;
        bundle(&folder, &tmp)
    })
    .await?;
    Ok(attachment(
        tokio::fs::File::from_std(file),
        "application/zip",
        &format!("sdmflow-{id}.zip"),
    ))
}

pub async fn portable(State(s): State<App>, Id(id): Id<String>) -> Result<Response> {
    let run = s.queue.completed(&id)?;
    if !matches!(run.kind, Kind::Prepare | Kind::Train | Kind::Enmeval) {
        return Err(Fault::bad(
            "SDMFLOW_PORTABLE_TYPE",
            "仅可导出来源完整的核查、建模或 ENMeval 工程",
        ));
    }
    let root = s.store.result(&id)?;
    let tmp = s.store.root.join("temporary");
    let permit = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    let file = blocking(move || {
        let _permit = permit;
        let stage = tempfile::tempdir_in(&tmp)?;
        let portable = stage.path().join("project");
        project::export_portable(&root, &portable, &project::Progress::default())?;
        bundle(&portable, &tmp)
    })
    .await?;
    Ok(attachment(
        tokio::fs::File::from_std(file),
        "application/zip",
        &format!("project-{id}.zip"),
    ))
}
