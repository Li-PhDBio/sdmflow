//! Checkpoint system for long-running tasks: save/resume progress.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Checkpoint state for a task.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    pub task_id: String,
    pub task_type: String,
    pub state: CheckpointState,
    pub progress: ProgressInfo,
    pub created_at: String,
    pub updated_at: String,
    pub resume_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CheckpointState {
    Available,
    Writing,
    Invalid,
    NotAvailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressInfo {
    pub total_steps: u64,
    pub completed_steps: u64,
    pub current_stage: String,
    pub details: Option<serde_json::Value>,
}

/// Save a checkpoint to disk.
pub fn save_checkpoint(checkpoint: &Checkpoint, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create checkpoint dir: {e}"))?;

    let filename = format!("checkpoint-{}.json", checkpoint.task_id);
    let path = dir.join(filename);

    // Write with .tmp first, then rename for atomicity
    let tmp_path = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(checkpoint)
        .map_err(|e| format!("Serialize error: {e}"))?;
    std::fs::write(&tmp_path, &json).map_err(|e| format!("Write error: {e}"))?;
    std::fs::rename(&tmp_path, &path).map_err(|e| format!("Rename error: {e}"))?;

    Ok(path)
}

/// Load a checkpoint from disk.
pub fn load_checkpoint(path: &Path) -> Result<Checkpoint, String> {
    let json = std::fs::read_to_string(path).map_err(|e| format!("Read error: {e}"))?;
    serde_json::from_str(&json).map_err(|e| format!("Parse error: {e}"))
}

/// List all checkpoints in a directory.
pub fn list_checkpoints(dir: &Path) -> Vec<PathBuf> {
    if !dir.exists() {
        return Vec::new();
    }
    let mut checkpoints = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.starts_with("checkpoint-") && name.ends_with(".json") {
                    checkpoints.push(path);
                }
            }
        }
    }
    checkpoints.sort();
    checkpoints
}

/// Delete a checkpoint file.
pub fn delete_checkpoint(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| format!("Delete error: {e}"))
}

/// Create a new checkpoint for a CV fold task.
pub fn new_fold_checkpoint(
    task_id: &str,
    fold_id: u32,
    total_folds: u32,
    pa_repetitions: u32,
) -> Checkpoint {
    let now = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
    Checkpoint {
        task_id: task_id.to_string(),
        task_type: "spatial_cv_fold".to_string(),
        state: CheckpointState::Available,
        progress: ProgressInfo {
            total_steps: total_folds as u64 * pa_repetitions as u64,
            completed_steps: 0,
            current_stage: format!("fold-{fold_id}/pa-0"),
            details: None,
        },
        created_at: now.clone(),
        updated_at: now,
        resume_hint: Some(format!("Resume from fold {fold_id}")),
    }
}

/// Update checkpoint progress.
pub fn update_progress(checkpoint: &mut Checkpoint, completed: u64, stage: &str) {
    checkpoint.progress.completed_steps = completed;
    checkpoint.progress.current_stage = stage.to_string();
    checkpoint.updated_at = chrono::Local::now()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_checkpoint_roundtrip() {
        let checkpoint = new_fold_checkpoint("test-task-1", 0, 5, 3);
        let json = serde_json::to_string(&checkpoint).unwrap();
        let loaded: Checkpoint = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.task_id, "test-task-1");
        assert_eq!(loaded.progress.total_steps, 15);
    }

    #[test]
    fn test_save_and_load_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let checkpoint = new_fold_checkpoint("test-save", 2, 5, 3);

        let path = save_checkpoint(&checkpoint, dir.path()).unwrap();
        assert!(path.exists());

        let loaded = load_checkpoint(&path).unwrap();
        assert_eq!(loaded.task_id, "test-save");
        assert_eq!(loaded.progress.current_stage, "fold-2/pa-0");
    }

    #[test]
    fn test_list_checkpoints() {
        let dir = tempfile::tempdir().unwrap();
        save_checkpoint(&new_fold_checkpoint("a", 0, 5, 3), dir.path()).unwrap();
        save_checkpoint(&new_fold_checkpoint("b", 1, 5, 3), dir.path()).unwrap();

        let list = list_checkpoints(dir.path());
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn test_delete_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_checkpoint(&new_fold_checkpoint("del-test", 0, 5, 3), dir.path()).unwrap();
        assert!(path.exists());
        delete_checkpoint(&path).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn test_update_progress() {
        let mut checkpoint = new_fold_checkpoint("update-test", 0, 5, 3);
        update_progress(&mut checkpoint, 5, "fold-1/pa-2");
        assert_eq!(checkpoint.progress.completed_steps, 5);
        assert_eq!(checkpoint.progress.current_stage, "fold-1/pa-2");
    }

    #[test]
    fn test_checkpoint_state_serialization() {
        let checkpoint = Checkpoint {
            task_id: "state-test".to_string(),
            task_type: "test".to_string(),
            state: CheckpointState::Writing,
            progress: ProgressInfo {
                total_steps: 10,
                completed_steps: 3,
                current_stage: "processing".to_string(),
                details: None,
            },
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:01:00Z".to_string(),
            resume_hint: Some("Resume from step 3".to_string()),
        };
        let json = serde_json::to_string(&checkpoint).unwrap();
        assert!(json.contains("\"WRITING\""));
        assert!(json.contains("\"state\""));
    }
}
