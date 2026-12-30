use axum::{
    Json,
    body::Body,
    extract::{Query, State},
};
use sdmflow_desktop::{example, project::Project};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tokio::io::AsyncWriteExt;

use crate::{
    App,
    error::{Fault, Result, blocking},
    jobs::{clean_name, now},
    storage::{id, key, read_json, segment, supported, write_json},
};

#[derive(Deserialize)]
pub struct Browse {
    #[serde(default)]
    path: String,
}
#[derive(Serialize)]
struct Entry {
    name: String,
    path: String,
    dir: bool,
    size: u64,
}
pub async fn files(State(s): State<App>, Query(q): Query<Browse>) -> Result<Json<Value>> {
    blocking(move || {
        let mut entries = Vec::new();
        if q.path.is_empty() {
            for name in ["data", "uploads", "examples", "derived"] {
                if name == "data" && s.store.data.is_none() {
                    continue;
                }
                entries.push(Entry {
                    name: name.into(),
                    path: name.into(),
                    dir: true,
                    size: 0,
                });
            }
        } else {
            for f in fs::read_dir(s.store.input(&q.path)?)? {
                let f = f?;
                let Ok(name) = f.file_name().into_string() else {
                    continue;
                };
                let ty = f.file_type()?;
                if segment(&name).is_err()
                    || !(ty.is_dir() || (ty.is_file() && supported(&f.path())))
                {
                    continue;
                }
                let path = format!("{}/{}", q.path, name);
                entries.push(Entry {
                    name,
                    path,
                    dir: ty.is_dir(),
                    size: f.metadata()?.len(),
                });
                if entries.len() > 20000 {
                    return Err(Fault::bad(
                        "SDMFLOW_DIRECTORY_LIMIT",
                        "单个目录超过两万项，请分子目录存放",
                    ));
                }
            }
        }
        entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.cmp(&b.name)));
        Ok(Json(json!({"path":q.path,"entries":entries})))
    })
    .await
}

#[derive(Deserialize)]
pub struct Upload {
    batch: String,
    name: String,
}
pub async fn upload(
    State(s): State<App>,
    Query(q): Query<Upload>,
    body: Body,
) -> Result<Json<Value>> {
    key(&q.batch)?;
    segment(&q.name)?;
    if !supported(Path::new(&q.name)) {
        return Err(Fault::bad("SDMFLOW_FORMAT", "支持 CSV、TIF 或 TIFF 文件"));
    }
    let folder = s.store.root.join("uploads").join(&q.batch);
    tokio::fs::create_dir_all(&folder).await?;
    if folder.is_symlink() {
        return Err(Fault::bad("SDMFLOW_PATH", "上传批次路径无效"));
    }
    let target = folder.join(&q.name);
    let _permit = s
        .uploads
        .try_acquire()
        .map_err(|_| Fault::conflict("同时上传文件过多，请稍后重试"))?;
    let temp = tempfile::NamedTempFile::new_in(&folder)?;
    let mut f = tokio::fs::File::from_std(temp.reopen()?);
    let mut chunks = body.into_data_stream();
    use futures_util::StreamExt;
    let mut bytes = 0u64;
    let mut header = Vec::new();
    while let Some(chunk) = chunks.next().await {
        let data = chunk.map_err(|_| Fault::bad("SDMFLOW_UPLOAD", "上传中断"))?;
        bytes += data.len() as u64;
        if bytes > s.limit {
            return Err(Fault(
                axum::http::StatusCode::PAYLOAD_TOO_LARGE,
                "SDMFLOW_UPLOAD_LIMIT".into(),
                "文件超过服务器上限".into(),
            ));
        }
        header.extend_from_slice(&data[..data.len().min(256 - header.len())]);
        f.write_all(&data).await?;
    }
    f.flush().await?;
    f.sync_data().await?;
    drop(f);
    check_header(&q.name, &header)?;
    temp.persist_noclobber(&target).map_err(|e| e.error)?;
    Ok(Json(
        json!({"path":format!("uploads/{}/{}",q.batch,q.name),"size":bytes}),
    ))
}

fn check_header(name: &str, h: &[u8]) -> Result<()> {
    let csv = name.to_ascii_lowercase().ends_with(".csv");
    let tiff = matches!(h.get(..4), Some(b"II*\0" | b"MM\0*" | b"II+\0" | b"MM\0+"));
    if h.is_empty() || (csv && h.contains(&0)) || (!csv && !tiff) {
        return Err(Fault::bad(
            "SDMFLOW_FILE_HEADER",
            "文件为空或内容与扩展名不符",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct Page {
    pub path: String,
    #[serde(default)]
    pub offset: usize,
    pub limit: Option<usize>,
}
pub fn page(path: PathBuf, q: Page) -> Result<Json<Value>> {
    if !q.path.to_ascii_lowercase().ends_with(".csv") {
        return Err(Fault::bad("SDMFLOW_FORMAT", "只支持 CSV 数据预览"));
    }
    let limit = q.limit.unwrap_or(50).clamp(1, 300);
    if q.offset > 10_000_000 {
        return Err(Fault::bad("SDMFLOW_OFFSET", "超出可预览范围"));
    }
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_path(path)?;
    let cell = |r: &csv::StringRecord| {
        r.iter()
            .take(256)
            .map(|v| v.chars().take(512).collect::<String>())
            .collect::<Vec<_>>()
    };
    let headers = cell(reader.headers()?);
    let mut rows = Vec::new();
    let mut truncated = reader.headers()?.len() > 256;
    for r in reader.records().skip(q.offset).take(limit + 1) {
        if rows.len() == limit {
            truncated = true;
            break;
        }
        let record = r?;
        rows.push(cell(&record));
    }
    Ok(Json(
        json!({"headers":headers,"rows":rows,"truncated":truncated,"offset":q.offset}),
    ))
}
pub async fn preview(State(s): State<App>, Query(q): Query<Page>) -> Result<Json<Value>> {
    blocking(move || page(s.store.input_file(&q.path)?, q)).await
}

pub async fn sample(State(s): State<App>) -> Result<Json<Value>> {
    blocking(move || {
        let key = "examples/abies-alba";
        let root = s.store.root.join(key);
        if !root.exists()
            && let Err(e) = example::export(&root)
            && !root.is_dir()
        {
            return Err(e.into());
        }
        let mut project: Project = read_json(&root.join("project.json"))?;
        crate::apply_new_project_defaults(&mut project);
        project.observations = Path::new(key).join(project.observations);
        for path in &mut project.layers {
            *path = Path::new(key).join(&*path);
        }
        Ok(Json(
            json!({"name":"欧洲冷杉 · Abies alba","project":project}),
        ))
    })
    .await
}

#[derive(Deserialize)]
pub struct Save {
    name: String,
    project: Project,
    #[serde(default)]
    editor: Option<Value>,
}
pub(crate) fn saved_record(r: Save, id: &str) -> Result<Value> {
    let name = clean_name(&r.name)?;
    let mut doc = json!({"name":name,"id":id,"created":now(),"project":r.project});
    if let Some(editor) = r.editor {
        if !editor.is_object() || serde_json::to_vec(&editor)?.len() > 1_048_576 {
            return Err(Fault::bad(
                "SDMFLOW_EDITOR_SIZE",
                "工作流草稿须为 JSON 对象，最大 1 MiB",
            ));
        }
        doc["editor"] = editor;
    }
    Ok(doc)
}

pub async fn save(State(s): State<App>, Json(r): Json<Save>) -> Result<Json<Value>> {
    let id = id();
    let path = s.store.project(&id)?;
    blocking(move || {
        let data = saved_record(r, &id)?;
        write_json(&path, &data)?;
        Ok(Json(data))
    })
    .await
}
pub async fn projects(State(s): State<App>) -> Result<Json<Vec<Value>>> {
    blocking(move || {
        let mut list = Vec::new();
        for item in fs::read_dir(s.store.root.join("projects"))? {
            let file = item?.path();
            if file.extension().is_none_or(|s| s != "json") {
                continue;
            }
            let v: Value = read_json(&file)?;
            list.push(json!({"name":v["name"],"created":v["created"],"id":v["id"]}));
        }
        list.sort_by_key(|v| std::cmp::Reverse(v["created"].as_u64()));
        Ok(Json(list))
    })
    .await
}
pub async fn project(
    State(s): State<App>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<Value>> {
    let file = s.store.project(&id)?;
    blocking(move || Ok(Json(read_json(&file)?))).await
}

pub async fn raster(State(s): State<App>, Query(q): Query<Browse>) -> Result<Json<Value>> {
    let permit = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    blocking(move || {
        let _permit = permit;
        let path = s.store.input_file(&q.path)?;
        Ok(Json(sdmflow_desktop::raster_metadata(&path)?))
    })
    .await
}
