//! One answer, on its own thread. The webview sees `assistant:event` while it is made and one
//! `assistant:finished` at the end; the thread leaves the registry and releases the module
//! before that last event, so a new question can follow at once.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use homedeck_ai::chat::ChatProvider;
use homedeck_ai::profile::{ProviderKind, ToolSupport};
use homedeck_assistant::{
    Answer, AssistantError, DemoProvider, Environment, Event, Question, answer, settings,
};
use homedeck_core::CancellationToken;
use homedeck_knowledge::packs::toolbox_over_everything;

use super::AssistantActivity;
use super::data::{invalid, open_store, sent_log};
use crate::commands::knowledge::Places;
use crate::dto::{AssistantEventKind, AssistantEventPayload, AssistantFinishedEvent};
use crate::error::{CommandError, CommandResult, code};
use crate::state::RunRegistry;

const MAX_QUESTION_CHARS: usize = 8000;
const MAX_PERIOD_CHARS: usize = 100;
const STOPPED: &str = "the answer stopped unexpectedly";

/// What the webview asked for, checked on the way in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRequest {
    pub question: String,
    pub conversation: Option<String>,
    pub pinned_period: Option<String>,
}

pub fn check_request(
    question: &str,
    conversation: Option<String>,
    pinned_period: Option<String>,
) -> CommandResult<SendRequest> {
    let question = question.trim();
    if question.is_empty() {
        return Err(invalid("the question is empty"));
    }
    if question.chars().count() > MAX_QUESTION_CHARS {
        return Err(invalid(format!(
            "the question is longer than {MAX_QUESTION_CHARS} characters"
        )));
    }
    let pinned_period = pinned_period
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    if pinned_period
        .as_deref()
        .is_some_and(|text| text.chars().count() > MAX_PERIOD_CHARS)
    {
        return Err(invalid("the period is too long"));
    }
    if let Some(id) = conversation.as_deref()
        && !homedeck_assistant::store::valid_conversation_id(id)
    {
        return Err(CommandError::coded(
            code::ASSISTANT_NO_CONVERSATION,
            "that is not a conversation of this application",
        ));
    }
    Ok(SendRequest {
        question: question.to_string(),
        conversation,
        pinned_period,
    })
}

fn provider_for(
    profile: &homedeck_ai::ProviderProfile,
) -> Result<Box<dyn ChatProvider>, AssistantError> {
    if profile.kind == ProviderKind::Demo {
        return Ok(Box::new(DemoProvider));
    }
    homedeck_ai_api::provider_for(profile).map_err(AssistantError::from)
}

/// Everything up to the last event, on the calling thread.
fn make_answer(
    places: &Places,
    enabled: bool,
    request: &SendRequest,
    cancel: &CancellationToken,
    on_event: &mut dyn FnMut(Event),
) -> Result<Answer, AssistantError> {
    let mut current = settings::load(&places.settings_dir)?;
    let profile = current.active().cloned().ok_or(AssistantError::NoProfile)?;
    let key = if profile.key_required || homedeck_ai_api::keys::has_profile_key(&profile.id) {
        homedeck_ai_api::keys::load_profile_key(&profile.id).ok()
    } else {
        None
    };
    let provider = provider_for(&profile)?;
    let active = places
        .active()
        .map_err(|error| AssistantError::Invalid(error.message))?;
    let now = homedeck_core::time::unix_timestamp_now();
    let toolbox = toolbox_over_everything(
        &active.index,
        &places.settings_dir,
        &places.data_dir,
        homedeck_chats::UtcSeconds(now),
        cancel,
    )
    .map_err(|error| AssistantError::Invalid(error.to_string()))?
    .toolbox;
    let store = open_store(places).map_err(|error| AssistantError::Invalid(error.message))?;
    let sent = sent_log(places);
    let _ = sent.prune(
        current.sent_log.retention_days,
        current.sent_log.max_megabytes.saturating_mul(1_048_576),
        now,
    );
    let env = Environment {
        provider: provider.as_ref(),
        toolbox: &toolbox,
        store: &store,
        sent_log: &sent,
        settings: &current,
        profile: &profile,
        enabled,
        key: key.as_deref(),
    };
    let given = answer(
        &env,
        &Question {
            conversation: request.conversation.as_deref(),
            text: &request.question,
            pinned_period: request.pinned_period.as_deref(),
            now_unix: now,
        },
        cancel,
        on_event,
    )?;
    if given.tools_unsupported
        && let Some(known) = current.profiles.iter_mut().find(|p| p.id == profile.id)
    {
        known.supports_tools = ToolSupport::No;
        let _ = settings::save(&places.settings_dir, &current);
    }
    Ok(given)
}

fn kind_of(event: Event) -> AssistantEventKind {
    match event {
        Event::Started { conversation_id } => AssistantEventKind::Started { conversation_id },
        Event::Delta(text) => AssistantEventKind::Delta { text },
        Event::ToolStarted { name } => AssistantEventKind::ToolStarted { name },
        Event::ToolFinished(step) => AssistantEventKind::Tool { step },
        Event::PeriodRequired => AssistantEventKind::PeriodRequired,
        Event::NoToolsMode => AssistantEventKind::NoTools,
    }
}

pub fn finished_of(
    run_id: &str,
    result: std::thread::Result<Result<Answer, AssistantError>>,
) -> AssistantFinishedEvent {
    let mut finished = AssistantFinishedEvent {
        run_id: run_id.to_string(),
        ok: false,
        cancelled: false,
        error: None,
        error_code: None,
        answer: None,
    };
    match result {
        Ok(Ok(given)) => {
            finished.ok = true;
            finished.cancelled = given.cancelled;
            finished.answer = Some(given);
        }
        Ok(Err(error)) => {
            let error = CommandError::from(error);
            finished.cancelled = error.code == Some(code::CANCELLED);
            finished.error = Some(error.message);
            finished.error_code = error.code;
        }
        Err(_) => {
            finished.error = Some(STOPPED.to_string());
            finished.error_code = Some(code::STOPPED_UNEXPECTEDLY);
        }
    }
    finished
}

/// Starts an answer and returns its run id. Refused while another is being made.
pub fn spawn_answer(
    runs: Arc<RunRegistry>,
    activity: Arc<AssistantActivity>,
    places: Places,
    enabled: bool,
    request: SendRequest,
    on_event: impl Fn(AssistantEventPayload) + Send + 'static,
    on_finished: impl FnOnce(AssistantFinishedEvent) + Send + 'static,
) -> CommandResult<String> {
    let (run_id, cancel) = runs.start();
    if !activity.begin(&run_id) {
        runs.finish(&run_id);
        return Err(CommandError::coded(
            code::ASSISTANT_BUSY,
            "an answer is already being made",
        ));
    }
    let thread_id = run_id.clone();
    let spawned = std::thread::Builder::new()
        .name("assistant-answer".to_string())
        .spawn(move || {
            // Unwind safety: nothing the closure touched is used again after a panic.
            let result = catch_unwind(AssertUnwindSafe(|| {
                make_answer(&places, enabled, &request, &cancel, &mut |event| {
                    on_event(AssistantEventPayload {
                        run_id: thread_id.clone(),
                        event: kind_of(event),
                    });
                })
            }));
            runs.finish(&thread_id);
            activity.end(&thread_id);
            on_finished(finished_of(&thread_id, result));
        });
    if let Err(error) = spawned {
        return Err(CommandError::new(format!(
            "cannot start the answer: {error}"
        )));
    }
    Ok(run_id)
}
