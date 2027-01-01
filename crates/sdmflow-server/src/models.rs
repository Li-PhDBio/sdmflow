//! Browse sealed single fits, ensemble groups and ENMeval candidates without
//! deserializing weights or accepting a file path from a filter.
use crate::{
    App,
    error::{Fault, Result, blocking},
    jobs::Kind,
    workflow::RunFiles,
};
use axum::{
    Json,
    extract::{Path as Id, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Filters {
    algo: Option<String>,
    id: Option<String>,
    kind: Option<String>,
    filtered_by: Option<String>,
    pa: Option<u64>,
    cv: Option<u64>,
    fold: Option<u64>,
    limit: Option<usize>,
    offset: usize,
}
impl Filters {
    fn check(&self) -> Result<usize> {
        let n = self.limit.unwrap_or(50);
        if !(1..=200).contains(&n)
            || self
                .kind
                .as_deref()
                .is_some_and(|k| !matches!(k, "single" | "ensemble" | "enmeval"))
            || self.pa == Some(0)
            || self.cv == Some(0)
            || self.id.as_ref().is_some_and(|s| s.len() > 512)
        {
            return Err(Fault::bad(
                "SDMFLOW_MODEL_QUERY",
                "模型范围或分页无效，每次可读取 1 到 200 个模型",
            ));
        }
        Ok(n)
    }
    fn accepts(&self, item: &Value) -> bool {
        [
            ("algorithm", &self.algo),
            ("id", &self.id),
            ("kind", &self.kind),
            ("filtered_by", &self.filtered_by),
        ]
        .iter()
        .all(|(k, v)| v.as_deref().is_none_or(|v| item[*k] == v))
            && [("pa", self.pa), ("cv", self.cv), ("fold", self.fold)]
                .iter()
                .all(|(k, v)| v.is_none_or(|n| item[*k] == n))
    }
}
fn invalid() -> Fault {
    Fault::model("SDMFLOW_CATALOG_INTEGRITY: 模型清单与封存文件不一致")
}
struct Page<'a> {
    query: &'a Filters,
    limit: usize,
    total: usize,
    items: Vec<Value>,
}
impl Page<'_> {
    fn append(
        &mut self,
        files: &RunFiles,
        file: &str,
        mut item: Value,
        detail: impl FnOnce() -> Result<Value>,
    ) -> Result<()> {
        let hash = files.digests.get(file).ok_or_else(invalid)?;
        if !self.query.accepts(&item) {
            return Ok(());
        }
        self.total += 1;
        if self.total <= self.query.offset || self.items.len() >= self.limit {
            return Ok(());
        }
        item["file"] = json!(file);
        item["sha256"] = json!(hash);
        if self.query.id.is_some() {
            item["detail"] = detail()?;
        }
        self.items.push(item);
        Ok(())
    }
    fn single(
        &mut self,
        files: &RunFiles,
        folder: &str,
        pa: u64,
        cv: u64,
        multi: bool,
    ) -> Result<()> {
        let key = format!("{folder}catalog.json");
        if !files.digests.contains_key(&key) {
            return Ok(());
        }
        let catalog = files.document(&key)?;
        let group = if multi {
            format!("PA{pa}_CV{cv}")
        } else {
            format!("PA{pa}")
        };
        for row in catalog["members"].as_array().ok_or_else(invalid)? {
            let algo = row["algo"].as_str().ok_or_else(invalid)?;
            let fold = row["fold"].as_u64().ok_or_else(invalid)?;
            let run = if fold == 0 {
                "allRun".into()
            } else {
                format!("RUN{fold}")
            };
            let file = if fold == 0 {
                format!("{folder}models.json")
            } else {
                format!("{folder}folds/RUN{fold}/{algo}/models.json")
            };
            if files.digests.get(&file).ok_or_else(invalid)?.as_str()
                != row["hash"].as_str().ok_or_else(invalid)?
            {
                return Err(invalid());
            }
            let item = json!({"id":format!("{group}_{run}_{algo}"),"kind":"single","algorithm":algo,
                "pa":pa,"cv":cv,"fold":fold,"position":row["position"],"member_count":1});
            self.append(files, &file, item, || {
                let mut data = files.document(&format!("{folder}metrics.json"))?;
                let model = &mut data[algo];
                if fold == 0 {
                    if let Some(m) = model.as_object_mut() {
                        m.remove("folds");
                    }
                    Ok(model.take())
                } else {
                    let detail = model["folds"]
                        .as_array_mut()
                        .and_then(|v| v.iter_mut().find(|x| x["fold"] == fold))
                        .ok_or_else(invalid)?;
                    Ok(detail.take())
                }
            })?;
        }
        Ok(())
    }
    fn groups(&mut self, files: &RunFiles) -> Result<()> {
        let index = "ensembles/index.json";
        if !files.digests.contains_key(index) {
            return Ok(());
        }
        let doc = files.document(index)?;
        for g in doc["groups"].as_array().ok_or_else(invalid)? {
            if g["active"] != true {
                continue;
            }
            let id = format!("ensembles/{}", g["path"].as_str().ok_or_else(invalid)?);
            let item = json!({"id":id,"kind":"ensemble","algorithm":g["method"],"group":g["group"],
                "member_count":g["effective_members"],"filtered_by":g["metric"],"threshold":g["threshold"]});
            self.append(files,&format!("{id}/models.json"),item,||{
                let policy=files.document(&format!("{id}/members.json"))?;
                Ok(json!({"scores":g["scores"],"metric":g["metric"],"members":policy["members"],
                    "weights":policy["primary_weights"],"selection_mode":g["mode"],"rule":g["rule"]}))
            })?
        }
        Ok(())
    }
    fn enm(&mut self, files: &RunFiles) -> Result<()> {
        let doc = files.document("enmeval.json")?;
        for row in doc["candidates"].as_array().ok_or_else(invalid)? {
            if row["status"] == "failed" {
                continue;
            }
            let id = format!("ENM{:03}", row["id"].as_u64().ok_or_else(invalid)?);
            let item = json!({"id":id,"kind":"enmeval","algorithm":doc["algorithm"],"rank":row["rank"],
                "position":0,"member_count":1,"fold":0});
            self.append(
                files,
                &format!("models/{id}.json"),
                item,
                || Ok(row.clone()),
            )?
        }
        Ok(())
    }
}
fn load(root: &Path, kind: Kind, query: &Filters) -> Result<Value> {
    let files = RunFiles::open(root)?;
    let mut page = Page {
        query,
        limit: query.check()?,
        total: 0,
        items: vec![],
    };
    match kind {
        Kind::Enmeval => page.enm(&files)?,
        Kind::Train | Kind::Assemble => {
            if files.digests.contains_key("runs.json") {
                let doc = files.document("runs.json")?;
                let runs = doc.as_array().ok_or_else(invalid)?;
                let multi = runs.iter().any(|r| r["cv"].as_u64().is_some_and(|n| n > 1));
                for run in runs {
                    let pa = run["pa"].as_u64().ok_or_else(invalid)?;
                    let cv = run["cv"].as_u64().ok_or_else(invalid)?;
                    page.single(&files, &format!("PA{pa}_RUN{cv}/"), pa, cv, multi)?;
                }
            } else {
                page.single(&files, "", 1, 1, false)?
            }
            page.groups(&files)?;
        }
        _ => {
            return Err(Fault::bad(
                "SDMFLOW_MODEL_SOURCE",
                "请选择已经拟合或重组的模型任务",
            ));
        }
    }
    Ok(json!({"total":page.total,"offset":query.offset,"limit":page.limit,"items":page.items}))
}
pub async fn list(
    State(s): State<App>,
    Id(id): Id<String>,
    Query(query): Query<Filters>,
) -> Result<Json<Value>> {
    let task = s.queue.completed(&id)?;
    let root = s.store.result(&id)?;
    let permit = s
        .readers
        .clone()
        .acquire_owned()
        .await
        .map_err(Fault::internal)?;
    blocking(move || {
        let _permit = permit;
        Ok(Json(load(&root, task.kind, &query)?))
    })
    .await
}
