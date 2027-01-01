//! Coordinate a port-only restart with in-flight writes across docker exec and the server.
//! The marker is durable across stalls and restarts. Clearing it is the
//! operator's explicit commit step, never a timeout while rollback is possible.
use crate::{
    error::{Fault, Result},
    jobs::{Record, now},
    storage::read_json,
};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

// The HTTP task may be cancelled while a blocking storage operation is still
// running. Both owners must release the same handle before the port can close.
tokio::task_local! {
    static WRITE_LEASE:std::sync::Arc<File>;
}
pub(crate) async fn protect<T>(lease: File, op: impl std::future::Future<Output = T>) -> T {
    WRITE_LEASE.scope(std::sync::Arc::new(lease), op).await
}
pub(crate) fn current() -> Option<std::sync::Arc<File>> {
    WRITE_LEASE.try_with(std::sync::Arc::clone).ok()
}

const FILE: &str = ".port-lease";

fn paused() -> Fault {
    Fault(
        axum::http::StatusCode::CONFLICT,
        "SDMFLOW_PORT_PAUSED".into(),
        "端口调整正在进行，写操作已暂停，请稍后重试".into(),
    )
}
fn open(root: &Path) -> Result<File> {
    let path = root.join(FILE);
    if path.is_symlink() {
        return Err(Fault::bad("SDMFLOW_PORT_LOCK", "端口状态文件路径不可用"));
    }
    Ok(File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?)
}
fn leased(f: &File) -> Result<bool> {
    Ok(f.metadata()?.len() != 0)
}
pub(crate) fn admit(root: &Path) -> Result<File> {
    let file = open(root)?;
    file.try_lock_shared().map_err(|_| paused())?;
    if leased(&file)? {
        return Err(paused());
    }
    Ok(file)
}
pub(crate) fn resume(root: &Path) -> Result<()> {
    let file = open(root)?;
    file.try_lock().map_err(|_| paused())?;
    file.set_len(0)?;
    file.sync_data()?;
    Ok(())
}
pub(crate) fn pause(root: &Path) -> Result<()> {
    let mut file = open(root)?;
    file.try_lock()
        .map_err(|_| Fault::conflict("正有上传或保存操作，请稍后再试"))?;
    if leased(&file)? {
        return Err(paused());
    }
    for entry in fs::read_dir(root.join("jobs"))? {
        let path = entry?.path();
        if path.extension().is_none_or(|v| v != "json") {
            continue;
        }
        let record: Record = read_json(&path)?;
        if record.run.status.active() {
            return Err(Fault::conflict(
                "排队、运行或取消中的任务尚未结束，本次不会重启",
            ));
        }
    }
    file.set_len(0)?;
    std::io::Seek::rewind(&mut file)?;
    file.write_all(&now().to_le_bytes())?;
    file.sync_data()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::blocking;
    #[tokio::test]
    async fn client_disconnect_does_not_release_an_active_blocking_write() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("jobs")).unwrap();
        let (started, entered) = tokio::sync::oneshot::channel();
        let (allow, wait) = std::sync::mpsc::channel::<()>();
        let (done, finish) = tokio::sync::oneshot::channel();
        let guard = admit(dir.path()).unwrap();
        let task = tokio::spawn(async move {
            protect(
                guard,
                blocking(move || {
                    let _ = started.send(());
                    let _ = wait.recv_timeout(std::time::Duration::from_secs(8));
                    let _ = done.send(());
                    Ok(())
                }),
            )
            .await
        });
        entered.await.unwrap();
        task.abort();
        let _ = task.await;
        let result = pause(dir.path());
        let _ = allow.send(());
        finish.await.unwrap();
        assert!(
            result.is_err(),
            "the lease changed while a storage write was still in progress"
        );
        for _ in 0..100 {
            if pause(dir.path()).is_ok() {
                resume(dir.path()).unwrap();
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("write lock was not released")
    }
}
