use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use homedeck_core::CancellationToken;
use homedeck_transcribe::{
    JobStatus, ProcessKind, ResourceMonitor, Stage, TranscribeError, TranscribeEvent,
    TranscribeOptions, TranscribeReport,
};
use tauri::{AppHandle, Emitter, Runtime, State};

use super::{
    EVENT, FINISHED_EVENT, RESOURCES_EVENT, STOPPED_UNEXPECTEDLY, busy, preferences, with_defaults,
};
use crate::dto::{TranscribeEventPayload, TranscribeFinishedEvent, TranscribeResourcesEvent};
use crate::error::{CommandError, CommandResult, code};
use crate::state::{AppState, RunRegistry, TranscribeActivity, TranscribeActivityKind};

const RESOURCE_INTERVAL: Duration = Duration::from_secs(1);

/// Starts a run and returns its id. Refused while the module is busy.
#[tauri::command]
pub fn start_transcription<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    options: TranscribeOptions,
) -> CommandResult<String> {
    let options = with_defaults(&app, options)?;
    let event_app = app.clone();
    let resources_app = app.clone();
    spawn_transcription(
        Arc::clone(&state.runs),
        Arc::clone(&state.transcribe),
        options,
        preferences(),
        RESOURCE_INTERVAL,
        move |event| {
            let _ = event_app.emit(EVENT, event);
        },
        move |event| {
            let _ = resources_app.emit(RESOURCES_EVENT, event);
        },
        move |event| {
            let folder = folder_to_reveal(&event);
            let _ = app.emit(FINISHED_EVENT, event);
            if let Some(folder) = folder {
                let config = homedeck_core::AppPaths::resolve()
                    .map(|paths| homedeck_core::config::load(&paths))
                    .unwrap_or_default();
                super::super::reveal::after_save(&folder, &config);
            }
        },
    )
}

/// Cancels a transcription, a comparison or an update. An unknown id is not an error:
/// the run may have finished between the button and this call.
#[tauri::command]
pub fn cancel_transcribe_run(state: State<'_, AppState>, run_id: String) -> CommandResult<()> {
    state.runs.cancel(&run_id);
    Ok(())
}

/// Runs the transcription on its own thread, with a second one sampling the machine's
/// load while it works. `on_finished` is called exactly once, after the run has left the
/// registry and released the module.
///
/// Free of any `AppHandle` so tests drive a real run and see exactly the events the
/// webview would receive.
#[allow(clippy::too_many_arguments)]
pub fn spawn_transcription(
    runs: Arc<RunRegistry>,
    activity: Arc<TranscribeActivity>,
    options: TranscribeOptions,
    preferences: BTreeMap<String, String>,
    resource_interval: Duration,
    on_event: impl Fn(TranscribeEventPayload) + Send + Sync + 'static,
    on_resources: impl Fn(TranscribeResourcesEvent) + Send + 'static,
    on_finished: impl FnOnce(TranscribeFinishedEvent) + Send + 'static,
) -> CommandResult<String> {
    let (run_id, cancel) = runs.start();
    if !activity.begin(&run_id, TranscribeActivityKind::Transcription) {
        runs.finish(&run_id);
        return Err(busy());
    }
    let thread_run_id = run_id.clone();
    std::thread::spawn(move || {
        let working: Arc<Mutex<BTreeMap<usize, (u32, ProcessKind)>>> = Arc::default();
        let (stop, stopped) = channel::<()>();
        let monitor_working = Arc::clone(&working);
        let monitor_run_id = thread_run_id.clone();
        let monitor = std::thread::spawn(move || {
            let mut monitor = ResourceMonitor::new();
            while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(resource_interval) {
                let processes: Vec<(usize, u32, ProcessKind)> = lock(&monitor_working)
                    .iter()
                    .map(|(job, (pid, kind))| (*job, *pid, *kind))
                    .collect();
                on_resources(TranscribeResourcesEvent {
                    run_id: monitor_run_id.clone(),
                    sample: monitor.sample(&processes),
                });
            }
        });

        let finished = finish_of(&thread_run_id, &cancel, || {
            homedeck_transcribe::run(&options, &preferences, &cancel, &|event| {
                track_process(&working, &event);
                on_event(TranscribeEventPayload {
                    run_id: thread_run_id.clone(),
                    event,
                });
            })
        });
        let _ = stop.send(());
        let _ = monitor.join();
        runs.finish(&thread_run_id);
        activity.end(&thread_run_id);
        on_finished(finished);
    });
    Ok(run_id)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps the pid working for each job, for the resource monitor.
fn track_process(working: &Mutex<BTreeMap<usize, (u32, ProcessKind)>>, event: &TranscribeEvent) {
    let TranscribeEvent::Stage {
        job,
        stage,
        pid,
        process,
    } = event
    else {
        return;
    };
    let finished = matches!(
        stage,
        Stage::Done | Stage::Failed | Stage::Skipped | Stage::Cancelled
    );
    let mut working = lock(working);
    match (pid, process) {
        (Some(pid), Some(kind)) if !finished => {
            working.insert(*job, (*pid, *kind));
        }
        _ => {
            working.remove(job);
        }
    }
}

/// The one `transcribe:finished` payload of a run, whatever the run does.
pub(super) fn finish_of(
    run_id: &str,
    cancel: &CancellationToken,
    run: impl FnOnce() -> Result<TranscribeReport, TranscribeError>,
) -> TranscribeFinishedEvent {
    let mut finished = TranscribeFinishedEvent {
        run_id: run_id.to_string(),
        ok: false,
        cancelled: false,
        error: None,
        error_code: None,
        result: None,
    };
    // Unwind safety: nothing the closure touched is used again after a panic.
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(report)) => {
            finished.ok = true;
            finished.cancelled = report.cancelled || cancel.is_cancelled();
            finished.result = Some(report);
        }
        Ok(Err(error)) => {
            let error = CommandError::from(error);
            finished.cancelled = error.code == Some(code::CANCELLED);
            finished.error = Some(error.message);
            finished.error_code = error.code;
        }
        Err(_) => {
            finished.error = Some(STOPPED_UNEXPECTEDLY.to_string());
            finished.error_code = Some(code::STOPPED_UNEXPECTEDLY);
        }
    }
    finished
}

/// The folder to show when a run ends: the common folder of several recordings, or the
/// one recording's own folder. Only a run that was not cancelled and transcribed
/// something.
pub fn folder_to_reveal(event: &TranscribeFinishedEvent) -> Option<PathBuf> {
    if !event.ok || event.cancelled {
        return None;
    }
    let report = event.result.as_ref()?;
    let done = report
        .jobs
        .iter()
        .find(|job| job.status == JobStatus::Done)?;
    if let Some(batch) = &report.batch_folder {
        return Some(PathBuf::from(batch));
    }
    done.outputs
        .first()
        .and_then(|output| Path::new(&output.path).parent())
        .map(Path::to_path_buf)
}
