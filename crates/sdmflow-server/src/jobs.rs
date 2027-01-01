//! A bounded serial queue. Each run owns an immutable request and a fresh output path.
use crate::{
    error::{Fault, Result},
    storage::{Store, id, read_json, write_json},
};
use sdmflow_desktop::project::{self, Progress, Project};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn clean_name(s: &str) -> Result<String> {
    let label = s.trim();
    if label.is_empty() || label.chars().count() > 80 || label.chars().any(char::is_control) {
        return Err(Fault::bad(
            "SDMFLOW_PROJECT_NAME",
            "工程名应包含 1 至 80 个可见字符",
        ));
    }
    Ok(label.into())
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Prepare,
    Validate,
    Train,
    Enmeval,
    Biomod,
    Project,
    Assemble,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Queued,
    Running,
    Cancelling,
    Completed,
    Failed,
    Cancelled,
}

impl Status {
    pub(crate) fn active(self) -> bool {
        matches!(self, Self::Running | Self::Queued | Self::Cancelling)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    name: String,
    kind: Kind,
    project: Project,
    source: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub status: Status,
    pub created: u64,
    pub message: String,
    pub source: Option<String>,
    pub error_code: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Record {
    #[serde(flatten)]
    pub run: Run,
    pub project: Project,
}

struct State {
    _workspace_lock: fs::File,
    store: Store,
    recent: Mutex<HashMap<String, (Run, Progress)>>,
    sender: mpsc::Sender<String>,
}

#[derive(Clone)]
pub struct Queue(Arc<State>);

impl Queue {
    pub fn open(store: Store) -> Result<Self> {
        let lock = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(store.root.join(".lock"))?;
        lock.try_lock()
            .map_err(|_| Fault::conflict("工作目录已被另一个 Sdmflow 实例占用"))?;
        let mut recent = HashMap::new();
        for entry in fs::read_dir(store.root.join("jobs"))? {
            let path = entry?.path();
            if path.extension().is_none_or(|s| s != "json") {
                continue;
            }
            let mut record: Record = read_json(&path)?;
            if store.job(&record.run.id)? != path {
                return Err(Fault::internal("工作记录标识不匹配"));
            }
            if record.run.status.active() {
                record.run.status = Status::Failed;
                record.run.message = "服务曾中断。可按此配置重跑，已验证的拟合将被复用。".into();
                record.run.error_code = Some("SDMFLOW_INTERRUPTED".into());
                write_json(&path, &record)?;
            }
            recent.insert(record.run.id.clone(), (record.run, Progress::default()));
        }
        let (sender, mut receiver) = mpsc::channel(16);
        let queue = Self(Arc::new(State {
            _workspace_lock: lock,
            store,
            recent: Mutex::new(recent),
            sender,
        }));
        let owner = Arc::downgrade(&queue.0);
        std::thread::Builder::new()
            .name("sdmflow-jobs".into())
            .spawn(move || {
                while let Some(id) = receiver.blocking_recv() {
                    let Some(shared) = owner.upgrade() else { break };
                    let q = Queue(shared);
                    if let Err(e) = q.consume(&id) {
                        q.failed(&id, e);
                    }
                }
            })?;
        Ok(queue)
    }

    pub fn active_jobs(&self) -> usize {
        self.0
            .recent
            .lock()
            .unwrap()
            .values()
            .filter(|(run, _)| run.status.active())
            .count()
    }
    pub fn list(&self) -> Vec<Run> {
        let mut data = self
            .0
            .recent
            .lock()
            .unwrap()
            .values()
            .map(|(run, p)| snapshot(run, p))
            .collect::<Vec<_>>();
        data.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
        data
    }

    pub fn get(&self, id: &str) -> Result<Run> {
        let map = self.0.recent.lock().unwrap();
        let (run, p) = map.get(id).ok_or_else(Fault::missing)?;
        Ok(snapshot(run, p))
    }

    pub fn completed(&self, id: &str) -> Result<Run> {
        let run = self.get(id)?;
        if run.status != Status::Completed {
            return Err(Fault::conflict("任务尚未生成完整结果"));
        }
        Ok(run)
    }

    pub fn submit(&self, req: Request) -> Result<Run> {
        let name = clean_name(&req.name)?;
        let mut source = None;
        if matches!(req.kind, Kind::Project | Kind::Assemble) {
            let orig = self.completed(req.source.as_deref().unwrap_or(""))?;
            let enm_projection = req.kind == Kind::Project && orig.kind == Kind::Enmeval;
            if !(enm_projection || matches!(orig.kind, Kind::Train | Kind::Assemble)) {
                return Err(Fault::conflict("请选用已完成的训练或集合模型"));
            }
            source = Some(orig.id);
        }
        let slot = self
            .0
            .sender
            .try_reserve()
            .map_err(|_| Fault::conflict("任务队列已满，请稍后再试"))?;
        let run = Run {
            id: id(),
            name,
            kind: req.kind,
            created: now(),
            status: Status::Queued,
            message: "等待计算资源".into(),
            source,
            error_code: None,
        };
        let path = self.0.store.job(&run.id)?;
        write_json(
            &path,
            &Record {
                run: run.clone(),
                project: req.project,
            },
        )?;
        self.0
            .recent
            .lock()
            .unwrap()
            .insert(run.id.clone(), (run.clone(), Progress::default()));
        slot.send(run.id.clone());
        Ok(run)
    }

    pub fn cancel(&self, id: &str) -> Result<Run> {
        let mut map = self.0.recent.lock().unwrap();
        let (run, p) = map.get_mut(id).ok_or_else(Fault::missing)?;
        if !run.status.active() {
            return Err(Fault::conflict("该任务已结束"));
        }
        p.cancel();
        run.status = Status::Cancelling;
        run.message = "已请求取消，等待当前计算停止".into();
        Ok(run.clone())
    }

    fn consume(&self, id: &str) -> Result<()> {
        let path = self.0.store.job(id)?;
        let mut record: Record = read_json(&path)?;
        let progress = {
            let mut map = self.0.recent.lock().unwrap();
            let (run, p) = map.get_mut(id).ok_or_else(Fault::missing)?;
            if !p.cancelled() {
                run.status = Status::Running;
                run.message = "正在校验输入".into();
            }
            record.run = run.clone();
            p.clone()
        };
        write_json(&path, &record)?;
        let work = || execute(&self.0.store, &record, &progress);
        let state =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| {
                Err(Fault::model(
                    "SDMFLOW_TASK_PANIC 计算已停止，请检查输入或配置",
                ))
            });
        let run = &mut record.run;
        match state {
            Ok(msg) => {
                run.status = Status::Completed;
                run.message = msg;
            }
            Err(_) if progress.cancelled() => {
                run.status = Status::Cancelled;
                run.message = "已取消，可按相同配置续跑".into();
            }
            Err(err) => {
                run.status = Status::Failed;
                run.error_code = Some(err.1);
                run.message = err.2;
            }
        }
        write_json(&path, &record)?;
        self.0
            .recent
            .lock()
            .unwrap()
            .insert(id.into(), (record.run, Progress::default()));
        Ok(())
    }

    fn failed(&self, id: &str, e: Fault) {
        if let Some((run, _)) = self.0.recent.lock().unwrap().get_mut(id) {
            run.status = Status::Failed;
            run.error_code = Some(e.1);
            run.message = e.2;
        }
    }
}
fn snapshot(run: &Run, p: &Progress) -> Run {
    let mut out = run.clone();
    if run.status == Status::Running {
        let msg = p.current();
        if !msg.is_empty() {
            out.message = msg;
        }
    }
    out
}

fn execute(store: &Store, record: &Record, progress: &Progress) -> Result<String> {
    if progress.cancelled() {
        return Err(Fault::conflict("已取消"));
    }
    let run = &record.run;
    let out = store.result(&run.id)?;
    if run.kind == Kind::Assemble
        && (!record.project.prediction_stacks.is_empty() || record.project.aoa)
    {
        return Err(Fault::bad(
            "SDMFLOW_ASSEMBLY_INPUT",
            "从归档重组只接受原始环境层，不对预测栈或未保存的 AOA 进行推断",
        ));
    }
    let is_enm = if run.kind == Kind::Project {
        let previous = run.source.as_deref().ok_or_else(Fault::missing)?;
        read_json::<Record>(&store.job(previous)?)?.run.kind == Kind::Enmeval
    } else {
        false
    };
    use crate::storage::Inputs;
    let inputs = match run.kind {
        Kind::Enmeval => Inputs::Enmeval,
        Kind::Biomod => Inputs::Biomod,
        Kind::Project if is_enm => Inputs::EnmProjection,
        Kind::Project | Kind::Assemble => Inputs::Projection,
        _ => Inputs::Training,
    };
    let config = store.local(&record.project, inputs)?;
    match run.kind {
        Kind::Prepare => {
            let state = project::prepare(&config, &out, progress)?;
            if !state.validation_ready {
                return Ok(format!("核查完成，分折需修正：{}", state.issues.join("、")));
            }
            Ok(format!("核查通过，共 {} 组任务", state.jobs))
        }
        Kind::Validate => {
            let eval = project::evaluate_folds(&config, &out, progress)?;
            Ok(format!(
                "仅验证已完成，{} 项拟合，{} 条折外记录。未重拟合全量模型。",
                eval.fits, eval.held_out
            ))
        }
        Kind::Biomod => {
            project::biomod::run(&config, &out, progress)?;
            Ok("biomod2 分析已完成，请核对有效样本和统计口径".into())
        }
        Kind::Enmeval => {
            project::enmeval::run(&config, &out, progress)?;
            Ok("ENMeval 完成，请核对候选、分区与评价依据".into())
        }
        Kind::Train => {
            project::run_with(&config, &out, progress)?;
            Ok("建模完成，请核对评分、告警和图层".into())
        }
        Kind::Project | Kind::Assemble => {
            let root = store.result(run.source.as_deref().ok_or_else(Fault::missing)?)?;
            if run.kind == Kind::Project {
                if is_enm {
                    project::enmeval::replay(&root, &config, &out, progress)?;
                } else {
                    project::project_batch(&root, &config, &out, progress)?;
                }
            } else {
                project::reassemble(&root, &config, &config.layers, &out, progress)?;
            }
            Ok("已有模型计算完成，未重新训练".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_is_exclusive_and_interrupted_records_survive() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path().join("ws"), None).unwrap();
        let run = Run {
            id: "test".into(),
            name: "demo".into(),
            kind: Kind::Train,
            status: Status::Running,
            created: 42,
            message: "training".into(),
            source: None,
            error_code: None,
        };
        write_json(
            &s.job("test").unwrap(),
            &Record {
                run,
                project: Project::default(),
            },
        )
        .unwrap();
        let q = Queue::open(s.clone()).unwrap();
        assert_eq!(q.get("test").unwrap().status, Status::Failed);
        assert!(Queue::open(s.clone()).is_err());
        drop(q);
        let next = Queue::open(s).unwrap();
        assert_eq!(
            next.get("test").unwrap().error_code.as_deref(),
            Some("SDMFLOW_INTERRUPTED")
        );
    }
}
