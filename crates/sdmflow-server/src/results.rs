//! Metadata for a completed run, including evaluation identity and publication status.
use crate::{
    App,
    error::{Fault, Result, blocking},
    jobs::Kind,
    storage::read_json,
};
use axum::{
    Json,
    extract::{Path as Id, State},
};
use sdmflow_desktop::{
    atlas::Atlas,
    project::{self, Preparation},
};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(super) fn index(root: &Path) -> Result<Vec<(String, u64)>> {
    let mut list = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for item in fs::read_dir(dir)? {
            let file = item?;
            let ty = file.file_type()?;
            if file.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if ty.is_dir() {
                stack.push(file.path());
                continue;
            }
            if !ty.is_file() {
                continue;
            }
            let path = file
                .path()
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            list.push((path, file.metadata()?.len()));
            if list.len() > 200_000 {
                return Err(Fault::model("SDMFLOW_RESULT_LIMIT 文件过多，请拆分任务"));
            }
        }
    }
    list.sort_unstable();
    Ok(list)
}
fn optional(root: &Path, name: &str) -> Result<Value> {
    let file = root.join(name);
    if !file.try_exists()? {
        return Ok(json!({}));
    }
    read_json(&file)
}
fn warnings(root: &Path) -> Result<Vec<Value>> {
    let file = root.join("convergence_warnings.csv");
    if !file.is_file() {
        return Ok(Vec::new());
    }
    csv::Reader::from_path(file)?
        .deserialize::<std::collections::BTreeMap<String, String>>()
        .take(5000)
        .map(|v| Ok(json!(v?)))
        .collect()
}
fn comparison(root: &Path, audit: &Value) -> Result<(Value, Value, Value)> {
    use sha2::{Digest, Sha256};
    let project = optional(root, "project.json")?;
    let obs = project["observations"].as_str().unwrap_or("");
    let training = audit["input_sha256"][obs].clone();
    let partitions = optional(root, "artifacts.json")?["calibration.csv"].clone();
    let path = root.join("samples.csv");
    if !training.is_string() || !partitions.is_string() || !path.is_file() {
        return Ok((training, partitions, Value::Null));
    }
    // Hash the resolved validation population, not model outputs, variables or paths.
    let mut digest = Sha256::new();
    digest.update(training.as_str().unwrap().as_bytes());
    digest.update(partitions.as_str().unwrap().as_bytes());
    let mut reader = csv::Reader::from_path(path)?;
    let headers = reader.headers()?;
    let fields = [
        "pixel_id",
        "source_row",
        "longitude",
        "latitude",
        "response",
        "fold",
    ];
    let Some(cols) = fields
        .map(|key| headers.iter().position(|name| name == key))
        .into_iter()
        .collect::<Option<Vec<_>>>()
    else {
        return Ok((training, partitions, Value::Null));
    };
    for record in reader.byte_records() {
        let record = record?;
        for &i in &cols {
            digest.update((record[i].len() as u64).to_le_bytes());
            digest.update(&record[i]);
        }
    }
    Ok((
        training,
        partitions,
        json!(format!("{:x}", digest.finalize())),
    ))
}

fn members(root: &Path, kind: Kind, issues: &mut Vec<String>) -> Vec<String> {
    if !matches!(kind, Kind::Train | Kind::Assemble) {
        return Vec::new();
    }
    match project::projection_catalog(root) {
        Ok(v) => v,
        Err(e) => {
            issues.push(format!("模型归档不可复用 · {e}"));
            Vec::new()
        }
    }
}

fn products(root: &Path, files: &[Value]) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for file in files {
        let path = file["path"].as_str().ok_or_else(Fault::missing)?;
        let Some(prefix) = path.strip_suffix("projection/index.json") else {
            continue;
        };
        let doc = optional(root, path)?;
        let Some(entries) = doc["products"].as_array() else {
            continue;
        };
        let missing = doc["unavailable"].as_array().map_or(0, Vec::len);
        if entries.is_empty() && missing == 0 {
            continue;
        }
        let group = if prefix.is_empty() {
            "base"
        } else {
            prefix.trim_end_matches('/')
        };
        out.push(json!({"group":group,"requested":entries.len()+missing,"generated":entries.len(),
            "scenarios":doc["scenarios"].as_array().map_or(0,Vec::len),"unavailable":doc["unavailable"]}));
    }
    Ok(out)
}

fn make_summary(root: &Path, kind: Kind) -> Result<Value> {
    let check = Preparation::load(root)?;
    let mut issues = check.as_ref().map(|a| a.issues.clone()).unwrap_or_default();
    let audit = optional(root, "audit.json")?;
    let prepared = optional(root, "preparation.json")?;
    let validation = if kind == Kind::Validate {
        json!(project::FoldEvaluation::load(root)?.ok_or_else(Fault::missing)?)
    } else {
        json!({})
    };
    let (training, calibration, identity) = comparison(root, &audit)?;
    let n = check
        .as_ref()
        .map(|a| a.records as u64)
        .or_else(|| audit["n_observations"].as_u64())
        .or_else(|| validation["records"].as_u64());
    let pos = prepared["jobs"]
        .as_array()
        .and_then(|x| x.last())
        .and_then(|j| j["presences"].as_u64())
        .or_else(|| audit["n_presences"].as_u64());
    let enmeval = optional(root, "enmeval.json")?;
    let members = if kind == Kind::Enmeval {
        enmeval["candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["status"] != "failed")
            .filter_map(|m| m["id"].as_u64().map(|id| format!("ENM{id:03}")))
            .collect()
    } else {
        members(root, kind, &mut issues)
    };
    let files = index(root)?
        .into_iter()
        .map(|(path, size)| json!({"path":path,"size":size}))
        .collect::<Vec<_>>();
    let layers = Atlas::scan(root)?
        .entries
        .into_iter()
        .enumerate()
        .map(|(i, e)| json!({"index":i,"name":e.name,"kind":format!("{:?}",e.kind)}))
        .collect::<Vec<_>>();
    let products = products(root, &files)?;
    let mut validation = validation;
    if let Some(v) = validation.as_object_mut() {
        v.remove("input_sha256");
    }
    let checks = prepared["jobs"].as_array().cloned().unwrap_or_default();
    Ok(json!({
        "validation_ready":check.map(|x|x.validation_ready),"issues":issues,
        "products":products,"records":n,"presences":pos,"members":members,"files":files,"layers":layers,
        "biomod":optional(root,"biomod.json")?,"enmeval":enmeval,"metrics":optional(root,"metrics.json")?,"thresholds":optional(root,"projection/thresholds.json")?,
        "warnings":warnings(root)?,"aoa":optional(root,"aoa.json")?,
        "cv_design":optional(root,"cv_design.json")?,"validation":validation,
        "training_sha256":training,"calibration_sha256":calibration,"comparison_sha256":identity,
        "reused_folds":audit["reused_folds"],"reused_full":audit["reused_full"],
        "checks":checks,"batch":optional(root,"runs.json")?,"execution":audit["execution"]
    }))
}

pub async fn summary(State(s): State<App>, Id(id): Id<String>) -> Result<Json<Value>> {
    let run = s.queue.completed(&id)?;
    let path = s.store.result(&id)?;
    let permit = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    blocking(move || {
        let _permit = permit;
        make_summary(&path, run.kind).map(Json)
    })
    .await
}

// This exercises the HTTP handlers against real, isolated workspaces.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, jobs::Queue, storage::Store};
    use std::sync::Arc;
    use tokio::sync::Semaphore;

    #[tokio::test]
    async fn runs_preserve_identity_when_only_output_options_change() {
        use crate::jobs::Status;
        let t = tempfile::tempdir().unwrap();
        let store = Store::new(t.path().join("ws"), None).unwrap();
        let queue = Queue::open(store.clone()).unwrap();
        let app = App {
            store,
            queue,
            limit: 1 << 20,
            token: [1; 32],
            uploads: Arc::new(Semaphore::new(2)),
            readers: Arc::new(Semaphore::new(2)),
            compute: Arc::new(Semaphore::new(3)),
            views: Default::default(),
        };
        let mut cfg = crate::inputs::sample(State(app.clone())).await.unwrap().0["project"].clone();
        let mut keys = Vec::new();
        for i in 0..3 {
            if i == 1 {
                cfg["binary_metrics"] = json!(["TSS"]);
            }
            if i == 2 {
                cfg["seed"] = json!(4242);
            }
            let req = serde_json::from_value(json!({"kind":"train","name":"demo","project":cfg}))
                .unwrap();
            let id = app.queue.submit(req).unwrap().id;
            tokio::time::timeout(std::time::Duration::from_secs(50), async {
                loop {
                    let run = app.queue.get(&id).unwrap();
                    if run.status == Status::Completed {
                        break;
                    }
                    assert_ne!(run.status, Status::Failed, "{}", run.message);
                    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                }
            })
            .await
            .unwrap();
            let output = summary(State(app.clone()), Id(id)).await.unwrap().0;
            assert_eq!(output["records"], 1234);
            if i == 1 {
                assert_eq!(output["products"][0]["requested"], 3);
                assert_eq!(output["products"][0]["generated"], 3);
                assert_eq!(output["products"][0]["group"], "base");
            }
            assert_eq!(output["comparison_sha256"].as_str().map(str::len), Some(64));
            keys.push(output["comparison_sha256"].clone());
        }
        assert_eq!(keys[0], keys[1]);
        assert_ne!(keys[0], keys[2]);
    }
}
