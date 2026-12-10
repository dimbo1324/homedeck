//! The module's only network access (I1's second exception, Q68): checking and applying
//! updates of the engine, the models and the catalog, each on a button.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use homedeck_core::CancellationToken;
use homedeck_transcribe::{ModelEntry, ToolsLayout, ToolsStatus, catalog};
use homedeck_transcribe_updates::{
    ApplyEvent, RollbackTarget, UpdateCheck, UpdateContext, UpdateSelection,
};
use tauri::{AppHandle, Emitter, Runtime, State};

use super::{
    STOPPED_UNEXPECTEDLY, UPDATE_EVENT, UPDATE_FINISHED_EVENT, blocking, busy, load_settings,
    tools_setting,
};
use crate::dto::{TranscribeUpdateEventPayload, TranscribeUpdateFinishedEvent};
use crate::error::{CommandError, CommandResult, code};
use crate::state::{AppState, RunRegistry, TranscribeActivity, TranscribeActivityKind};

/// What is installed and what is published. Reaches GitHub and Hugging Face.
#[tauri::command]
pub async fn check_transcribe_updates(
    state: State<'_, AppState>,
    tools_dir: Option<String>,
) -> CommandResult<UpdateCheck> {
    let activity = Arc::clone(&state.transcribe);
    blocking(move || {
        let context = update_context(tools_dir)?;
        let check = homedeck_transcribe_updates::check(&context, &CancellationToken::new())
            .map_err(CommandError::from)?;
        activity.remember_check(context.layout.root(), &check);
        Ok(check)
    })
    .await
}

/// Downloads, verifies and installs the selected items, reporting each.
#[tauri::command]
pub fn start_transcribe_update<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    check: UpdateCheck,
    selection: UpdateSelection,
    tools_dir: Option<String>,
) -> CommandResult<String> {
    let context = update_context(tools_dir)?;
    if !state
        .transcribe
        .is_last_check(context.layout.root(), &check)
    {
        return Err(CommandError::coded(
            code::NOT_IN_CHECK,
            "this is not the last update check made for this tools folder; check again",
        ));
    }
    let event_app = app.clone();
    spawn_update(
        Arc::clone(&state.runs),
        Arc::clone(&state.transcribe),
        context,
        check,
        selection,
        move |event| {
            let _ = event_app.emit(UPDATE_EVENT, event);
        },
        move |event| {
            let _ = app.emit(UPDATE_FINISHED_EVENT, event);
        },
    )
}

/// Puts back the engine build or model file an update replaced.
#[tauri::command]
pub async fn rollback_transcribe_component(
    state: State<'_, AppState>,
    target: RollbackTarget,
    tools_dir: Option<String>,
) -> CommandResult<ToolsStatus> {
    let activity = Arc::clone(&state.transcribe);
    let runs = Arc::clone(&state.runs);
    blocking(move || {
        let _held = Held::claim(&runs, &activity, TranscribeActivityKind::Update)?;
        let context = update_context(tools_dir.clone())?;
        homedeck_transcribe_updates::rollback(&context, &target).map_err(CommandError::from)?;
        Ok(status_for(tools_dir))
    })
    .await
}

#[tauri::command]
pub async fn add_local_transcribe_model(
    entry: ModelEntry,
    tools_dir: Option<String>,
) -> CommandResult<ToolsStatus> {
    blocking(move || {
        catalog::add_local_model(&layout_for(tools_dir.clone())?, entry)
            .map_err(CommandError::from)?;
        Ok(status_for(tools_dir))
    })
    .await
}

#[tauri::command]
pub async fn remove_local_transcribe_model(
    id: String,
    tools_dir: Option<String>,
) -> CommandResult<ToolsStatus> {
    blocking(move || {
        catalog::remove_local_model(&layout_for(tools_dir.clone())?, &id)
            .map_err(CommandError::from)?;
        Ok(status_for(tools_dir))
    })
    .await
}

/// The module held by a short command for as long as it runs, released however it ends,
/// a panic included.
struct Held<'a> {
    runs: &'a RunRegistry,
    activity: &'a TranscribeActivity,
    run_id: String,
}

impl<'a> Held<'a> {
    fn claim(
        runs: &'a RunRegistry,
        activity: &'a TranscribeActivity,
        kind: TranscribeActivityKind,
    ) -> CommandResult<Self> {
        let (run_id, _cancel) = runs.start();
        if !activity.begin(&run_id, kind) {
            runs.finish(&run_id);
            return Err(busy());
        }
        Ok(Self {
            runs,
            activity,
            run_id,
        })
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.runs.finish(&self.run_id);
        self.activity.end(&self.run_id);
    }
}

fn status_for(tools_dir: Option<String>) -> ToolsStatus {
    let settings = load_settings();
    let setting = tools_setting(tools_dir, &settings);
    homedeck_transcribe::status(setting.as_deref(), &settings.model_preferences)
}

fn layout_for(tools_dir: Option<String>) -> CommandResult<ToolsLayout> {
    let settings = load_settings();
    let setting = tools_setting(tools_dir, &settings);
    homedeck_transcribe::resolve_tools_dir_from_env(setting.as_deref())
        .map(|(root, _)| ToolsLayout::new(root))
        .ok_or_else(|| {
            CommandError::coded(
                code::NO_APP_DIRECTORIES,
                "cannot determine the transcription tools folder",
            )
        })
}

/// The updater's view of this machine: the tools folder, the platform, and how to read
/// and smoke-test an engine through `homedeck-transcribe`.
fn update_context(tools_dir: Option<String>) -> CommandResult<UpdateContext> {
    UpdateContext::for_installed_tools(layout_for(tools_dir)?).map_err(CommandError::from)
}

/// The update on its own thread; `on_finished` is called exactly once, after the run has
/// left the registry and released the module.
pub fn spawn_update(
    runs: Arc<RunRegistry>,
    activity: Arc<TranscribeActivity>,
    context: UpdateContext,
    check: UpdateCheck,
    selection: UpdateSelection,
    on_event: impl Fn(TranscribeUpdateEventPayload) + Send + Sync + 'static,
    on_finished: impl FnOnce(TranscribeUpdateFinishedEvent) + Send + 'static,
) -> CommandResult<String> {
    let (run_id, cancel) = runs.start();
    if !activity.begin(&run_id, TranscribeActivityKind::Update) {
        runs.finish(&run_id);
        return Err(busy());
    }
    let thread_run_id = run_id.clone();
    std::thread::spawn(move || {
        let mut finished = TranscribeUpdateFinishedEvent {
            run_id: thread_run_id.clone(),
            ok: false,
            error: None,
            error_code: None,
            result: None,
        };
        // Unwind safety: nothing the closure touched is used again after a panic.
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            homedeck_transcribe_updates::apply(
                &context,
                &check,
                &selection,
                &cancel,
                &|event: ApplyEvent| {
                    on_event(TranscribeUpdateEventPayload {
                        run_id: thread_run_id.clone(),
                        event,
                    });
                },
            )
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
