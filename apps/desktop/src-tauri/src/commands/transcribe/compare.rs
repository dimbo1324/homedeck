use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use homedeck_transcribe::CompareOptions;
use tauri::{AppHandle, Emitter, Runtime, State};

use super::{COMPARE_EVENT, COMPARE_FINISHED_EVENT, STOPPED_UNEXPECTEDLY, busy, preferences};
use crate::dto::{TranscribeCompareEventPayload, TranscribeCompareFinishedEvent};
use crate::error::{CommandError, CommandResult, code};
use crate::state::{AppState, RunRegistry, TranscribeActivity, TranscribeActivityKind};

/// Starts a comparison of models on a fragment of one recording and returns its id.
#[tauri::command]
pub fn start_model_comparison<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    mut options: CompareOptions,
) -> CommandResult<String> {
    if options.tools_dir.is_none() {
        options.tools_dir = super::load_settings().tools_dir;
    }
    let event_app = app.clone();
    spawn_comparison(
        Arc::clone(&state.runs),
        Arc::clone(&state.transcribe),
        options,
        preferences(),
        move |event| {
            let _ = event_app.emit(COMPARE_EVENT, event);
        },
        move |event| {
            let _ = app.emit(COMPARE_FINISHED_EVENT, event);
        },
    )
}

/// The comparison on its own thread; `on_finished` is called exactly once, after the run
/// has left the registry and released the module.
pub fn spawn_comparison(
    runs: Arc<RunRegistry>,
    activity: Arc<TranscribeActivity>,
    options: CompareOptions,
    preferences: BTreeMap<String, String>,
    on_event: impl Fn(TranscribeCompareEventPayload) + Send + Sync + 'static,
    on_finished: impl FnOnce(TranscribeCompareFinishedEvent) + Send + 'static,
) -> CommandResult<String> {
    let (run_id, cancel) = runs.start();
    if !activity.begin(&run_id, TranscribeActivityKind::Comparison) {
        runs.finish(&run_id);
        return Err(busy());
    }
    let thread_run_id = run_id.clone();
    std::thread::spawn(move || {
        let mut finished = TranscribeCompareFinishedEvent {
            run_id: thread_run_id.clone(),
            ok: false,
            error: None,
            error_code: None,
            result: None,
        };
        // Unwind safety: nothing the closure touched is used again after a panic.
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            homedeck_transcribe::compare(&options, &preferences, &cancel, &|event| {
                on_event(TranscribeCompareEventPayload {
                    run_id: thread_run_id.clone(),
                    event,
                });
            })
        }));
        match outcome {
            Ok(Ok(report)) => {
                finished.ok = true;
                finished.result = Some(report);
            }
            Ok(Err(error)) => {
                let error = CommandError::from(error);
                finished.error = Some(error.message);
                finished.error_code = error.code;
            }
            Err(_) => {
                finished.error = Some(STOPPED_UNEXPECTEDLY.to_string());
                finished.error_code = Some(code::STOPPED_UNEXPECTEDLY);
            }
        }
        runs.finish(&thread_run_id);
        activity.end(&thread_run_id);
        on_finished(finished);
    });
    Ok(run_id)
}
