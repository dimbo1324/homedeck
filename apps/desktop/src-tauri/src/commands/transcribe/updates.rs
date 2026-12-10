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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use homedeck_transcribe_updates::{CatalogUpdate, ItemState};

    use super::*;

    fn empty_check() -> UpdateCheck {
        UpdateCheck {
            checked_utc: "2026-12-10T20:00:00Z".to_string(),
            engines: Vec::new(),
            files: Vec::new(),
            catalog: CatalogUpdate {
                state: ItemState::UpToDate,
                installed_sha256: None,
                latest_sha256: None,
                added_models: Vec::new(),
                error: None,
            },
            news: Vec::new(),
            news_errors: Vec::new(),
        }
    }

    fn registries() -> (Arc<RunRegistry>, Arc<TranscribeActivity>) {
        (
            Arc::new(RunRegistry::default()),
            Arc::new(TranscribeActivity::default()),
        )
    }

    #[test]
    fn a_short_command_holds_the_module_until_it_is_dropped() {
        let (runs, activity) = registries();
        let held = Held::claim(&runs, &activity, TranscribeActivityKind::Update).unwrap();
        assert_eq!(activity.current(), Some(TranscribeActivityKind::Update));
        assert!(runs.is_running(&held.run_id));
        let run_id = held.run_id.clone();
        drop(held);
        assert_eq!(activity.current(), None);
        assert!(!runs.is_running(&run_id));
        assert!(Held::claim(&runs, &activity, TranscribeActivityKind::Update).is_ok());
    }

    #[test]
    fn a_second_claim_is_refused_with_the_busy_code_and_changes_nothing() {
        let (runs, activity) = registries();
        let first = Held::claim(&runs, &activity, TranscribeActivityKind::Update).unwrap();
        let refused = Held::claim(&runs, &activity, TranscribeActivityKind::Update)
            .err()
            .unwrap();
        assert_eq!(refused.code, Some(code::TRANSCRIBE_BUSY));
        assert_eq!(activity.current(), Some(TranscribeActivityKind::Update));
        assert!(runs.is_running(&first.run_id));
        drop(first);
        assert_eq!(activity.current(), None);
    }

    #[test]
    fn a_claim_is_refused_while_a_run_or_a_comparison_is_active() {
        for kind in [
            TranscribeActivityKind::Transcription,
            TranscribeActivityKind::Comparison,
        ] {
            let (runs, activity) = registries();
            assert!(activity.begin("run-held", kind));
            let refused = Held::claim(&runs, &activity, TranscribeActivityKind::Update)
                .err()
                .unwrap();
            assert_eq!(refused.code, Some(code::TRANSCRIBE_BUSY));
            assert_eq!(activity.current(), Some(kind));
        }
    }

    #[test]
    fn a_panic_while_holding_releases_the_module() {
        let (runs, activity) = registries();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _held = Held::claim(&runs, &activity, TranscribeActivityKind::Update).unwrap();
            panic!("the update failed");
        }));
        assert!(outcome.is_err());
        assert_eq!(activity.current(), None);
        assert!(Held::claim(&runs, &activity, TranscribeActivityKind::Update).is_ok());
    }

    #[test]
    fn an_error_while_holding_releases_the_module() {
        let (runs, activity) = registries();
        let attempt = || -> CommandResult<()> {
            let _held = Held::claim(&runs, &activity, TranscribeActivityKind::Update)?;
            Err(CommandError::coded(code::NOTHING_TO_ROLL_BACK, "nothing"))
        };
        assert_eq!(
            attempt().unwrap_err().code,
            Some(code::NOTHING_TO_ROLL_BACK)
        );
        assert_eq!(activity.current(), None);
    }

    #[test]
    fn an_update_is_refused_while_the_module_is_busy() {
        let (runs, activity) = registries();
        assert!(activity.begin("run-held", TranscribeActivityKind::Transcription));
        let tools = tempfile::tempdir().unwrap();
        let context =
            UpdateContext::for_installed_tools(ToolsLayout::new(tools.path().to_path_buf()))
                .unwrap();
        let refused = spawn_update(
            Arc::clone(&runs),
            Arc::clone(&activity),
            context,
            empty_check(),
            UpdateSelection::default(),
            |_| {},
            |_| panic!("a refused update never finishes"),
        )
        .unwrap_err();
        assert_eq!(refused.code, Some(code::TRANSCRIBE_BUSY));
        assert_eq!(
            activity.current(),
            Some(TranscribeActivityKind::Transcription)
        );
    }

    #[test]
    fn an_update_that_selects_nothing_finishes_once_and_frees_the_module() {
        let (runs, activity) = registries();
        let tools = tempfile::tempdir().unwrap();
        let context =
            UpdateContext::for_installed_tools(ToolsLayout::new(tools.path().to_path_buf()))
                .unwrap();
        let (sender, receiver) = channel();
        let run_id = spawn_update(
            Arc::clone(&runs),
            Arc::clone(&activity),
            context,
            empty_check(),
            UpdateSelection::default(),
            |_| {},
            move |event| sender.send(event).unwrap(),
        )
        .unwrap();
        let finished = receiver.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(finished.run_id, run_id);
        assert!(receiver.recv_timeout(Duration::from_millis(300)).is_err());
        assert!(!runs.is_running(&run_id));
        assert_eq!(activity.current(), None);
    }
}
