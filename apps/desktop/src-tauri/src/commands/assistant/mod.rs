//! The Assistant module (Q69, stage T3): a conversation with a model over the Telegram
//! archive. The model finds facts only through the tools of `homedeck-knowledge`; the loop, the
//! conversations and the sent log are `homedeck-assistant`; the provider that reaches a network
//! is `homedeck-ai-api`, started here only by a question the user asked, with the switch of
//! `Config::ai_api_enabled` on (invariant I1). The demo provider answers on this computer.
//!
//! Every command checks its arguments before any work starts. A key crosses the boundary
//! inbound only; what leaves is whether one is stored.

pub mod data;
pub mod errors;
mod names;
pub mod run;

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, MutexGuard};

use homedeck_ai::profile::ProviderProfile;
use homedeck_assistant::AssistantSettings;
use homedeck_assistant::store::ConversationInfo;
use homedeck_assistant::store::sent_log::SentEntry;
use homedeck_core::CancellationToken;
use tauri::{AppHandle, Emitter, Runtime, State};

use super::blocking;
use super::knowledge::{Places, emitter, keep_indexed};
use crate::dto::{AssistantConversationView, AssistantStatus};
use crate::error::CommandResult;
use crate::state::AppState;

pub const EVENT: &str = "assistant:event";
pub const FINISHED_EVENT: &str = "assistant:finished";

/// Whether an answer is being made. One at a time: a second question while one is under way
/// would interleave two streams in one conversation.
#[derive(Default)]
pub struct AssistantActivity {
    current: Mutex<Option<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AssistantActivity {
    pub fn begin(&self, run_id: &str) -> bool {
        let mut current = lock(&self.current);
        if current.is_some() {
            return false;
        }
        *current = Some(run_id.to_string());
        true
    }

    pub fn end(&self, run_id: &str) {
        let mut current = lock(&self.current);
        if current.as_deref() == Some(run_id) {
            *current = None;
        }
    }

    pub fn is_busy(&self) -> bool {
        lock(&self.current).is_some()
    }
}

fn enabled() -> bool {
    homedeck_core::AppPaths::resolve()
        .map(|paths| homedeck_core::config::load(&paths).ai_api_enabled)
        .unwrap_or(false)
}

#[tauri::command]
pub fn assistant_status(state: State<'_, AppState>) -> CommandResult<AssistantStatus> {
    data::status(&Places::resolve()?, enabled(), state.assistant.is_busy())
}

#[tauri::command]
pub fn assistant_load_settings() -> CommandResult<AssistantSettings> {
    data::load_settings(&Places::resolve()?)
}

/// The built-in starting profiles, for adding one that was deleted.
#[tauri::command]
pub fn assistant_presets() -> Vec<ProviderProfile> {
    homedeck_ai::profile::presets()
}

#[tauri::command]
pub fn assistant_save_settings(settings: AssistantSettings) -> CommandResult<AssistantSettings> {
    data::save_settings(&Places::resolve()?, settings)
}

#[tauri::command]
pub fn assistant_save_profile(profile: ProviderProfile) -> CommandResult<AssistantSettings> {
    data::save_profile(&Places::resolve()?, profile)
}

#[tauri::command]
pub fn assistant_select_profile(profile_id: String) -> CommandResult<AssistantSettings> {
    data::select_profile(&Places::resolve()?, &profile_id)
}

#[tauri::command]
pub fn assistant_delete_profile(profile_id: String) -> CommandResult<AssistantSettings> {
    data::delete_profile(&Places::resolve()?, &profile_id)
}

/// Stores a key in the credential store and answers whether one is stored now.
#[tauri::command]
pub fn assistant_set_key(profile_id: String, key: String) -> CommandResult<bool> {
    data::set_key(&Places::resolve()?, &profile_id, &key)
}

#[tauri::command]
pub fn assistant_clear_key(profile_id: String) -> CommandResult<bool> {
    data::clear_key(&Places::resolve()?, &profile_id)
}

/// The models the provider lists; also a check that the address and the key work.
#[tauri::command]
pub async fn assistant_list_models(profile_id: String) -> CommandResult<Vec<String>> {
    blocking(move || {
        data::list_models(
            &Places::resolve()?,
            enabled(),
            &profile_id,
            &CancellationToken::new(),
        )
    })
    .await
}

/// Starts an answer and returns its run id.
#[tauri::command]
pub fn assistant_send<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    question: String,
    conversation_id: Option<String>,
    pinned_period: Option<String>,
) -> CommandResult<String> {
    let request = run::check_request(&question, conversation_id, pinned_period)?;
    let places = Places::resolve()?;
    // The archive in use is brought up to date before the model searches it.
    if let Ok(active) = places.active() {
        keep_indexed(&state.knowledge, &active, emitter(&app));
    }
    let events = app.clone();
    run::spawn_answer(
        Arc::clone(&state.runs),
        Arc::clone(&state.assistant),
        places,
        enabled(),
        request,
        move |event| {
            let _ = events.emit(EVENT, event);
        },
        move |event| {
            let _ = app.emit(FINISHED_EVENT, event);
        },
    )
}

/// Stops an answer. An unknown id is not an error: it may have just finished.
#[tauri::command]
pub fn assistant_cancel(state: State<'_, AppState>, run_id: String) -> CommandResult<()> {
    state.runs.cancel(&run_id);
    Ok(())
}

#[tauri::command]
pub fn assistant_conversations(search: Option<String>) -> CommandResult<Vec<ConversationInfo>> {
    data::conversations(&Places::resolve()?, search.as_deref())
}

#[tauri::command]
pub fn assistant_conversation(conversation_id: String) -> CommandResult<AssistantConversationView> {
    data::conversation(&Places::resolve()?, &conversation_id)
}

#[tauri::command]
pub fn assistant_rename_conversation(conversation_id: String, title: String) -> CommandResult<()> {
    data::rename(&Places::resolve()?, &conversation_id, &title)
}

#[tauri::command]
pub fn assistant_delete_conversation(conversation_id: String) -> CommandResult<()> {
    data::delete(&Places::resolve()?, &conversation_id)
}

/// What was sent to the provider in a conversation: every request body, without the key.
#[tauri::command]
pub fn assistant_sent_log(conversation_id: String) -> CommandResult<Vec<SentEntry>> {
    data::entries(&Places::resolve()?, &conversation_id)
}

/// The names behind the conversation's pseudonyms, for this screen only.
#[tauri::command]
pub async fn assistant_pseudonyms(
    conversation_id: String,
) -> CommandResult<Vec<crate::dto::AssistantPseudonym>> {
    super::blocking(move || names::pseudonyms(&Places::resolve()?, &conversation_id)).await
}

#[tauri::command]
pub fn assistant_clear_sent_log() -> CommandResult<()> {
    data::clear_sent_log(&Places::resolve()?)
}
