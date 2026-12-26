//! Tauri commands behind the speech-model download card in Settings.
//!
//! Spec: docs/specs/2026-12-08-asr-model-download-spec.md. A download starts
//! only from `asr_model_download`, which the UI calls after the user accepts a
//! consent dialog; nothing is fetched on app start. The download runs on its own
//! thread and reports through events, like the diarization add-on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::asr_model_download::{self as download, DownloadProgress, ModelStatus};
use crate::AppState;

pub(crate) const PROGRESS_EVENT: &str = "asr-model-progress";
pub(crate) const FINISHED_EVENT: &str = "asr-model-finished";

/// Whether a progress update is worth an event: at most one per 200 ms, but a
/// finished file or the last byte always goes out.
fn should_emit_progress(
    progress: &DownloadProgress,
    since_last: std::time::Duration,
    last_done_files: usize,
) -> bool {
    progress.done_files != last_done_files
        || progress.done_bytes >= progress.total_bytes
        || since_last >= std::time::Duration::from_millis(200)
}

/// Id and cancel flag of the download in flight. One at a time: two would race
/// on the same disk and bandwidth.
static RUNNING: Mutex<Option<(String, Arc<AtomicBool>)>> = Mutex::new(None);

struct RunningSlotGuard;

impl Drop for RunningSlotGuard {
    fn drop(&mut self) {
        // A poisoned lock still holds the data; clear it so later downloads can start.
        let mut slot = RUNNING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = None;
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DownloadFinished {
    pub(crate) id: String,
    pub(crate) ok: bool,
    pub(crate) code: Option<String>,
    pub(crate) detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelsOverview {
    pub(crate) models: Vec<ModelStatus>,
    /// Id of the model being downloaded now, if any.
    pub(crate) downloading: Option<String>,
}

fn running_id() -> Option<String> {
    RUNNING
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|(id, _)| id.clone()))
}

#[tauri::command]
pub(crate) fn asr_models_status(state: State<'_, AppState>) -> ModelsOverview {
    let runtime = state.whisper_runtime_clone();
    let mut models = download::status(&state.data_root);
    for model in &mut models {
        model.bundled = crate::bundled_model_folder_exists(&runtime, model.id);
    }
    ModelsOverview {
        models,
        downloading: running_id(),
    }
}

/// Starts downloading one model in the background and returns at once.
#[tauri::command]
pub(crate) fn asr_model_download(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let spec = download::find(&id).ok_or_else(|| "ไม่รู้จักโมเดลนี้".to_string())?;
    if !spec.pinned() {
        return Err(download::DownloadError::NotPinned.detail());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = RUNNING
            .lock()
            .map_err(|_| "download state is unavailable".to_string())?;
        if slot.is_some() {
            return Err("กำลังดาวน์โหลดโมเดลอื่นอยู่".to_string());
        }
        *slot = Some((id.clone(), Arc::clone(&cancel)));
    }

    let data_root = state.data_root.clone();
    std::thread::spawn(move || {
        // Frees the single download slot even if the download thread panics.
        let slot_guard = RunningSlotGuard;
        let progress_app = app.clone();
        // A fast link would otherwise emit one event per 256 KiB chunk. Send at most
        // one every 200 ms, but never drop a file boundary or the final update.
        let last_emit = Mutex::new((std::time::Instant::now(), 0usize));
        let on_progress = move |progress: DownloadProgress| {
            let mut last = last_emit
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !should_emit_progress(&progress, last.0.elapsed(), last.1) {
                return;
            }
            *last = (std::time::Instant::now(), progress.done_files);
            let _ = progress_app.emit(PROGRESS_EVENT, progress);
        };
        let free = crate::disk_guard::free_disk_bytes(&download::models_root(&data_root))
            .or_else(|| crate::disk_guard::free_disk_bytes(&data_root));
        let result = download::build_client(download::ALLOWED_HOSTS, false).and_then(|client| {
            download::install(
                &data_root,
                &spec,
                &client,
                download::ALLOWED_HOSTS,
                false,
                free,
                &cancel,
                &on_progress,
            )
        });
        drop(slot_guard);
        let finished = match result {
            Ok(()) => DownloadFinished {
                id: spec.id.to_string(),
                ok: true,
                code: None,
                detail: None,
            },
            Err(error) => {
                crate::logging::log_line!(
                    "[asr-model] download of {} stopped: {}",
                    spec.id,
                    error.code()
                );
                DownloadFinished {
                    id: spec.id.to_string(),
                    ok: false,
                    code: Some(error.code().to_string()),
                    detail: Some(error.detail()),
                }
            }
        };
        let _ = app.emit(FINISHED_EVENT, finished);
    });
    Ok(())
}

/// Asks the running download to stop. The partial file is kept so it can resume.
#[tauri::command]
pub(crate) fn asr_model_cancel() -> Result<(), String> {
    if let Some((_, cancel)) = RUNNING
        .lock()
        .map_err(|_| "download state is unavailable".to_string())?
        .as_ref()
    {
        cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// Deletes a downloaded model and any partial download of it.
#[tauri::command]
pub(crate) fn asr_model_remove(id: String, state: State<'_, AppState>) -> Result<(), String> {
    if download::find(&id).is_none() {
        return Err("ไม่รู้จักโมเดลนี้".to_string());
    }
    // Hold the slot lock while deleting so a download of this model cannot start
    // between the check and the removal.
    let slot = RUNNING
        .lock()
        .map_err(|_| "download state is unavailable".to_string())?;
    check_remove_allowed(slot.as_ref().map(|(running, _)| running.as_str()), &id)?;
    download::remove(&state.data_root, &id).map_err(|error| error.to_string())
}

/// Refuses to remove a model while a download of that same model is running.
fn check_remove_allowed(running: Option<&str>, id: &str) -> Result<(), String> {
    if running == Some(id) {
        return Err("กำลังดาวน์โหลดอยู่ ยกเลิกก่อนแล้วค่อยลบ".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn remove_is_refused_only_for_the_model_being_downloaded() {
        assert!(check_remove_allowed(None, "a").is_ok());
        assert!(check_remove_allowed(Some("b"), "a").is_ok());
        assert!(check_remove_allowed(Some("a"), "a").is_err());
    }

    #[test]
    fn running_slot_guard_clears_the_slot_even_when_poisoned() {
        // Single test owns the global slot so parallel tests cannot interfere.
        *RUNNING.lock().unwrap() = Some(("m".to_string(), Arc::new(AtomicBool::new(false))));
        assert_eq!(running_id().as_deref(), Some("m"));
        drop(RunningSlotGuard);
        assert_eq!(running_id(), None);

        let poisoner = std::thread::spawn(|| {
            let mut slot = RUNNING.lock().unwrap();
            *slot = Some(("p".to_string(), Arc::new(AtomicBool::new(false))));
            panic!("poison the slot");
        });
        assert!(poisoner.join().is_err());
        assert!(RUNNING.lock().is_err());
        drop(RunningSlotGuard);
        let slot = RUNNING.lock().unwrap_or_else(|p| p.into_inner());
        assert!(slot.is_none());
    }

    #[test]
    fn progress_events_are_throttled_but_boundaries_always_go_out() {
        let at = |done_bytes, done_files| DownloadProgress {
            done_bytes,
            total_bytes: 100,
            done_files,
            total_files: 2,
        };
        assert!(!should_emit_progress(
            &at(10, 0),
            Duration::from_millis(50),
            0
        ));
        assert!(should_emit_progress(
            &at(10, 0),
            Duration::from_millis(250),
            0
        ));
        assert!(should_emit_progress(
            &at(50, 1),
            Duration::from_millis(1),
            0
        ));
        assert!(should_emit_progress(
            &at(100, 1),
            Duration::from_millis(1),
            1
        ));
    }
}
