//! What the assistant's screens read and write: profiles, keys, settings, conversations and the
//! sent log. Everything takes the places it works in, so tests run it in a temporary folder.
//!
//! A key comes in through [`set_key`] and never goes back out: the screens learn only whether
//! one is stored.

use std::collections::HashMap;

use homedeck_ai::chat::Block;
use homedeck_ai::profile::{DEMO_PROFILE_ID, ProviderKind, ProviderProfile};
use homedeck_assistant::store::sent_log::{SentEntry, SentLog};
use homedeck_assistant::store::{
    ConversationInfo, ConversationStore, TurnRole, TurnStatus, conversations_path, sent_log_dir,
    valid_conversation_id,
};
use homedeck_assistant::{AssistantSettings, replay_step, settings};
use homedeck_core::CancellationToken;

use super::errors::ai_code;
use crate::commands::knowledge::Places;
use crate::dto::{
    AssistantCitationView, AssistantConversationView, AssistantProfileView, AssistantStatus,
    AssistantTurnRole, AssistantTurnView,
};
use crate::error::{CommandError, CommandResult, code};

const MAX_KEY_CHARS: usize = 4096;
const MAX_TITLE_CHARS: usize = 120;
const MAX_SEARCH_CHARS: usize = 200;
const LIST_LIMIT: u32 = 200;

pub fn invalid(message: impl std::fmt::Display) -> CommandError {
    CommandError::coded(code::ASSISTANT_INVALID, message)
}

pub fn load_settings(places: &Places) -> CommandResult<AssistantSettings> {
    Ok(settings::load(&places.settings_dir)?)
}

pub fn save_settings(places: &Places, new: AssistantSettings) -> CommandResult<AssistantSettings> {
    settings::save(&places.settings_dir, &new)?;
    load_settings(places)
}

pub fn view_of(profile: &ProviderProfile) -> AssistantProfileView {
    AssistantProfileView {
        key_stored: profile.key_required && homedeck_ai_api::keys::has_profile_key(&profile.id),
        cloud: profile.is_cloud(),
        host: (profile.kind != ProviderKind::Demo)
            .then(|| profile.host())
            .flatten(),
        profile: profile.clone(),
    }
}

pub fn status(places: &Places, enabled: bool, busy: bool) -> CommandResult<AssistantStatus> {
    let settings = load_settings(places)?;
    Ok(AssistantStatus {
        enabled,
        active_profile: settings.active_profile.clone(),
        profiles: settings.profiles.iter().map(view_of).collect(),
        busy,
    })
}

pub fn save_profile(places: &Places, profile: ProviderProfile) -> CommandResult<AssistantSettings> {
    let mut current = load_settings(places)?;
    if profile.id == DEMO_PROFILE_ID && profile.kind != ProviderKind::Demo {
        return Err(invalid("the demo profile stays the demo"));
    }
    current.upsert(profile);
    save_settings(places, current)
}

pub fn select_profile(places: &Places, id: &str) -> CommandResult<AssistantSettings> {
    let mut current = load_settings(places)?;
    if current.profile(id).is_none() {
        return Err(CommandError::coded(
            code::ASSISTANT_NO_PROFILE,
            format!("there is no profile {id:?}"),
        ));
    }
    current.active_profile = id.to_string();
    save_settings(places, current)
}

/// The demo profile cannot be deleted. The key of a deleted profile goes with it.
pub fn delete_profile(places: &Places, id: &str) -> CommandResult<AssistantSettings> {
    if id == DEMO_PROFILE_ID {
        return Err(invalid("the demo profile cannot be deleted"));
    }
    let mut current = load_settings(places)?;
    current.profiles.retain(|profile| profile.id != id);
    if current.active_profile == id {
        current.active_profile = DEMO_PROFILE_ID.to_string();
    }
    let saved = save_settings(places, current)?;
    let _ = homedeck_ai_api::keys::clear_profile_key(id);
    Ok(saved)
}

fn known_profile(places: &Places, id: &str) -> CommandResult<ProviderProfile> {
    load_settings(places)?.profile(id).cloned().ok_or_else(|| {
        CommandError::coded(
            code::ASSISTANT_NO_PROFILE,
            format!("there is no profile {id:?}"),
        )
    })
}

pub fn set_key(places: &Places, profile_id: &str, key: &str) -> CommandResult<bool> {
    let profile = known_profile(places, profile_id)?;
    let key = key.trim();
    if key.is_empty() || key.chars().count() > MAX_KEY_CHARS || key.chars().any(char::is_control) {
        return Err(invalid("that is not a usable key"));
    }
    if !profile.key_required {
        return Err(invalid("this profile needs no key"));
    }
    homedeck_ai_api::keys::store_profile_key(&profile.id, key)?;
    Ok(homedeck_ai_api::keys::has_profile_key(&profile.id))
}

pub fn clear_key(places: &Places, profile_id: &str) -> CommandResult<bool> {
    let profile = known_profile(places, profile_id)?;
    homedeck_ai_api::keys::clear_profile_key(&profile.id)?;
    Ok(homedeck_ai_api::keys::has_profile_key(&profile.id))
}

/// The models the provider lists. A network call, so only with the switch on.
pub fn list_models(
    places: &Places,
    enabled: bool,
    profile_id: &str,
    cancel: &CancellationToken,
) -> CommandResult<Vec<String>> {
    let profile = known_profile(places, profile_id)?;
    match profile.kind {
        ProviderKind::Demo => return Ok(vec![profile.model]),
        ProviderKind::Anthropic if !enabled => {
            return Ok(homedeck_ai::profile::ANTHROPIC_MODELS
                .iter()
                .map(|model| (*model).to_string())
                .collect());
        }
        _ => {}
    }
    if !enabled {
        return Err(CommandError::coded(
            code::AI_DISABLED,
            "sending to a model is switched off in the settings",
        ));
    }
    let key = homedeck_ai_api::keys::load_profile_key(&profile.id).ok();
    if profile.key_required && key.is_none() {
        return Err(CommandError::coded(
            code::NO_STORED_KEY,
            "no key is stored for this profile",
        ));
    }
    homedeck_ai_api::list_models(&profile, key.as_deref(), cancel).map_err(|error| {
        let coded = ai_code(&error);
        CommandError::new(error).with_code(coded)
    })
}

pub fn open_store(places: &Places) -> CommandResult<ConversationStore> {
    Ok(ConversationStore::open(&conversations_path(
        &places.data_dir,
    ))?)
}

pub fn sent_log(places: &Places) -> SentLog {
    SentLog::new(sent_log_dir(&places.data_dir))
}

fn checked_id(id: &str) -> CommandResult<()> {
    if valid_conversation_id(id) {
        Ok(())
    } else {
        Err(CommandError::coded(
            code::ASSISTANT_NO_CONVERSATION,
            "that is not a conversation of this application",
        ))
    }
}

pub fn conversations(
    places: &Places,
    search: Option<&str>,
) -> CommandResult<Vec<ConversationInfo>> {
    if search.is_some_and(|text| text.chars().count() > MAX_SEARCH_CHARS) {
        return Err(invalid("the search is too long"));
    }
    Ok(open_store(places)?.list(search, LIST_LIMIT)?)
}

pub fn rename(places: &Places, id: &str, title: &str) -> CommandResult<()> {
    checked_id(id)?;
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(invalid("a title is 1 to 120 characters"));
    }
    open_store(places)?.rename(id, title)?;
    Ok(())
}

/// Takes the sent log of the conversation with it.
pub fn delete(places: &Places, id: &str) -> CommandResult<()> {
    checked_id(id)?;
    open_store(places)?.delete(id)?;
    sent_log(places).remove_conversation(id)?;
    Ok(())
}

pub fn entries(places: &Places, id: &str) -> CommandResult<Vec<SentEntry>> {
    checked_id(id)?;
    Ok(sent_log(places).entries(id)?)
}

pub fn clear_sent_log(places: &Places) -> CommandResult<()> {
    Ok(sent_log(places).clear()?)
}

/// The stored turns as the screen draws them: questions, and answers with the steps (tool
/// calls and what they found) that led to them. The text of a model's interim remarks, said
/// while it was still searching, is not an answer and is not drawn as one.
pub fn conversation(places: &Places, id: &str) -> CommandResult<AssistantConversationView> {
    checked_id(id)?;
    let store = open_store(places)?;
    let info = store.get(id)?;
    let mut calls: HashMap<String, (String, serde_json::Value)> = HashMap::new();
    let mut steps = Vec::new();
    let mut turns = Vec::new();
    for turn in store.turns(id)? {
        match turn.role {
            TurnRole::User => {
                let text = text_of(&turn.blocks);
                turns.push(AssistantTurnView {
                    seq: turn.seq,
                    role: AssistantTurnRole::User,
                    text,
                    cancelled: false,
                    steps: Vec::new(),
                    citations: Vec::new(),
                    input_tokens: None,
                    output_tokens: None,
                    period_required: false,
                });
            }
            TurnRole::Tool => {
                for block in &turn.blocks {
                    if let Block::ToolResult {
                        call_id,
                        content,
                        is_error,
                    } = block
                        && let Some((name, arguments)) = calls.get(call_id)
                    {
                        steps.push(replay_step(name, arguments, content, *is_error));
                    }
                }
            }
            TurnRole::Assistant => {
                let has_calls = turn
                    .blocks
                    .iter()
                    .any(|block| matches!(block, Block::ToolCall { .. }));
                for block in &turn.blocks {
                    if let Block::ToolCall {
                        id,
                        name,
                        arguments,
                    } = block
                    {
                        calls.insert(id.clone(), (name.clone(), arguments.clone()));
                    }
                }
                if has_calls {
                    continue;
                }
                let taken = std::mem::take(&mut steps);
                let period_required = taken
                    .iter()
                    .any(|step| step.is_error && step.outcome.starts_with("period_required"));
                turns.push(AssistantTurnView {
                    seq: turn.seq,
                    role: AssistantTurnRole::Assistant,
                    text: text_of(&turn.blocks),
                    cancelled: turn.status == TurnStatus::Cancelled,
                    steps: taken,
                    citations: store
                        .citations(turn.id)?
                        .into_iter()
                        .map(|(source, verified)| AssistantCitationView {
                            chat_id: source.chat_id,
                            msg_id: source.msg_id,
                            verified,
                        })
                        .collect(),
                    input_tokens: turn.input_tokens,
                    output_tokens: turn.output_tokens,
                    period_required,
                });
            }
        }
    }
    Ok(AssistantConversationView {
        id: info.id,
        title: info.title,
        profile_id: info.profile_id,
        model: info.model,
        turns,
    })
}

fn text_of(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
