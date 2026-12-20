use std::collections::HashMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use homedeck_chats::library;
use jiff::Timestamp;
use server_common::api::{Accepted, AddChat, ChatView, UpdateChat};
use server_common::ctl::CollectorChat;
use server_db::chats::{self, ChatRow, LibraryRow, NewLibraryEntry};

use crate::auth::Caller;
use crate::chat_key::{self, ChatTarget};
use crate::collector;
use crate::failure::{ApiFailure, ApiResult};
use crate::input::{
    ApiJson, ApiQuery, ConfirmQuery, clean_lang, clean_name, clean_reference, clean_tags,
    require_confirm,
};
use crate::library_sync;
use crate::state::AppState;

pub(crate) struct Merged {
    pub(crate) ref_key: Option<String>,
    pub(crate) view: ChatView,
}

/// The library as the owner sees it: `chats.toml` for what exists and is enabled, the
/// database for the owner's settings and the archive's counters, the collector for the phase.
pub(crate) async fn merged(state: &AppState) -> Result<Vec<Merged>, ApiFailure> {
    let library = match library_sync::load(state.env.paths.chats_toml()).await {
        Ok(library) => library,
        Err(message) => {
            tracing::warn!(%message, "chats.toml could not be read; listing the database's view");
            Default::default()
        }
    };
    let rows = chats::library(&state.pool).await?;
    let chat_rows = chats::all(&state.pool).await?;
    let snapshot = collector::snapshot(state).await;
    let live: HashMap<i64, &CollectorChat> = snapshot
        .as_ref()
        .map(|cached| {
            cached
                .status
                .chats
                .iter()
                .map(|chat| (chat.chat_id, chat))
                .collect()
        })
        .unwrap_or_default();
    let by_key: HashMap<&str, &LibraryRow> =
        rows.iter().map(|row| (row.ref_key.as_str(), row)).collect();
    let by_id: HashMap<i64, &ChatRow> = chat_rows.iter().map(|chat| (chat.chat_id, chat)).collect();
    let now = Timestamp::now();

    let mut out = Vec::new();
    let mut covered: Vec<i64> = Vec::new();
    for entry in &library.entries {
        let key = chats::ref_key(&entry.reference);
        let row = by_key.get(key.as_str()).copied();
        let chat_id = row.and_then(|row| row.chat_id);
        if let Some(id) = chat_id {
            covered.push(id);
        }
        let chat = chat_id.and_then(|id| by_id.get(&id).copied());
        let collector_chat = chat_id.and_then(|id| live.get(&id).copied());
        let mut view = base_view(
            chats::display_reference(&entry.reference),
            chat,
            collector_chat,
            now,
        );
        view.name = entry
            .name
            .clone()
            .or_else(|| row.and_then(|row| row.name.clone()));
        view.enabled = entry.enabled;
        view.local_only = row.map_or_else(
            || chats::is_invitation(&entry.reference),
            |row| row.local_only,
        );
        view.tags = row.map(|row| row.tags.clone()).unwrap_or_default();
        view.lang_hint = row.and_then(|row| row.lang_hint.clone()).or(view.lang_hint);
        view.resolution = row.and_then(|row| row.resolution.clone());
        view.chat_id = chat_id;
        out.push(Merged {
            ref_key: Some(key),
            view,
        });
    }
    for chat in &chat_rows {
        if covered.contains(&chat.chat_id) {
            continue;
        }
        let collector_chat = live.get(&chat.chat_id).copied();
        let mut view = base_view(chat.chat_id.to_string(), Some(chat), collector_chat, now);
        view.chat_id = Some(chat.chat_id);
        view.enabled = chat.enabled;
        view.local_only = chat.local_only;
        view.tags = chat.tags.clone();
        view.lang_hint = chat.lang_hint.clone();
        out.push(Merged {
            ref_key: None,
            view,
        });
    }
    Ok(out)
}

fn base_view(
    reference: String,
    chat: Option<&ChatRow>,
    live: Option<&CollectorChat>,
    now: Timestamp,
) -> ChatView {
    let last_at = chat
        .and_then(ChatRow::last)
        .or_else(|| live.and_then(|chat| chat.newest_date));
    let phase = live.map(|chat| chat.phase.clone());
    let lag_s = (phase.as_deref() == Some("live"))
        .then(|| last_at.map(|last| (now.as_second() - last.as_second()).max(0)))
        .flatten();
    ChatView {
        reference,
        name: None,
        chat_id: None,
        title: chat.and_then(|chat| chat.title.clone()),
        username: chat.and_then(|chat| chat.username.clone()),
        kind: chat.and_then(|chat| chat.kind.clone()),
        enabled: true,
        local_only: false,
        tags: Vec::new(),
        lang_hint: chat.and_then(|chat| chat.lang_hint.clone()),
        messages: chat.map_or(0, |chat| chat.message_count),
        first_at: chat.and_then(ChatRow::first),
        last_at,
        phase,
        paused: live.is_some_and(|chat| chat.paused),
        lag_s,
        resolution: None,
    }
}

pub(crate) async fn list(State(state): State<AppState>) -> ApiResult<Vec<ChatView>> {
    Ok(Json(
        merged(&state)
            .await?
            .into_iter()
            .map(|item| item.view)
            .collect(),
    ))
}

fn library_failure(message: String) -> ApiFailure {
    if message.contains("already in the library") {
        ApiFailure::conflict(message)
    } else {
        ApiFailure::bad_request(message)
    }
}

pub(crate) async fn add(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<AddChat>,
) -> Result<(StatusCode, Json<ChatView>), ApiFailure> {
    let reference = clean_reference(&body.reference)?;
    let name = clean_name(body.name)?;
    let tags = clean_tags(body.tags)?;
    let lang = clean_lang(body.lang_hint)?;
    let local_only = body
        .local_only
        .unwrap_or_else(|| chats::is_invitation(&reference));

    let path = state.env.paths.chats_toml();
    let (file_ref, file_name) = (reference.clone(), name.clone());
    let added = tokio::task::spawn_blocking(move || {
        library::add_entry(&path, &file_ref, file_name.as_deref())
    })
    .await?;
    added.map_err(|error| library_failure(error.to_string()))?;

    let entry = NewLibraryEntry {
        reference: &reference,
        name: name.as_deref(),
        local_only,
        tags: &tags,
        lang_hint: lang.as_deref(),
        added_by: &caller.actor,
    };
    let key = match chats::insert_library_entry(&state.pool, &entry).await {
        Ok(key) => key,
        Err(error) => {
            let path = state.env.paths.chats_toml();
            let undo = reference.clone();
            let _ = tokio::task::spawn_blocking(move || library::remove_entry(&path, &undo)).await;
            return Err(error.into());
        }
    };
    collector::reload_library(&state, &caller).await;
    let view = merged(&state)
        .await?
        .into_iter()
        .find(|item| item.ref_key.as_deref() == Some(key.as_str()))
        .map(|item| item.view)
        .ok_or_else(|| ApiFailure::internal("the new library entry is missing from the listing"))?;
    Ok((StatusCode::CREATED, Json(view)))
}

pub(crate) async fn update(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    ApiJson(body): ApiJson<UpdateChat>,
) -> ApiResult<ChatView> {
    if body.enabled.is_none()
        && body.local_only.is_none()
        && body.tags.is_none()
        && body.lang_hint.is_none()
        && body.name.is_none()
    {
        return Err(ApiFailure::bad_request("nothing to change"));
    }
    let target = chat_key::resolve(&state, &key).await?;
    let tags = body.tags.map(clean_tags).transpose()?;
    let lang = clean_lang(body.lang_hint)?;
    let name = clean_name(body.name)?;

    if body.enabled.is_some() || name.is_some() {
        let entry = target.require_entry()?.reference.clone();
        let path = state.env.paths.chats_toml();
        let (enabled, new_name) = (body.enabled, name.clone());
        let edited = tokio::task::spawn_blocking(move || -> Result<(), library::LibraryError> {
            if let Some(enabled) = enabled {
                library::set_enabled(&path, &entry, enabled)?;
            }
            if let Some(new_name) = &new_name {
                library::rename(&path, &entry, new_name)?;
            }
            Ok(())
        })
        .await?;
        edited.map_err(|error| ApiFailure::bad_request(error.to_string()))?;
    }

    let ref_key = target.ref_key.clone().unwrap_or_default();
    chats::update_settings(
        &state.pool,
        &ref_key,
        target.chat_id,
        body.local_only,
        tags.as_deref(),
        lang.as_deref(),
        body.enabled,
    )
    .await?;
    if let (Some(name), Some(key)) = (&name, &target.ref_key) {
        sqlx::query("UPDATE library_entries SET name = $2, updated_at = now() WHERE ref_key = $1")
            .bind(key)
            .bind(name)
            .execute(&state.pool)
            .await?;
    }
    collector::reload_library(&state, &caller).await;
    view_of(&state, &target).await.map(Json)
}

async fn view_of(state: &AppState, target: &ChatTarget) -> Result<ChatView, ApiFailure> {
    merged(state)
        .await?
        .into_iter()
        .find(|item| {
            (target.ref_key.is_some() && item.ref_key == target.ref_key)
                || (target.chat_id.is_some() && item.view.chat_id == target.chat_id)
        })
        .map(|item| item.view)
        .ok_or_else(|| ApiFailure::not_found("the chat is no longer listed"))
}

pub(crate) async fn remove(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    ApiQuery(query): ApiQuery<ConfirmQuery>,
    body: axum::body::Bytes,
) -> ApiResult<Accepted> {
    require_confirm(
        query.confirm || crate::input::body_confirm(&body),
        "deleting a chat",
    )?;
    let target = chat_key::resolve(&state, &key).await?;
    let entry = target.require_entry()?.reference.clone();
    let path = state.env.paths.chats_toml();
    let removed = tokio::task::spawn_blocking(move || library::remove_entry(&path, &entry)).await?;
    removed.map_err(|error| ApiFailure::bad_request(error.to_string()))?;
    if let Some(ref_key) = &target.ref_key {
        chats::delete_library_entry(&state.pool, ref_key).await?;
    }
    collector::reload_library(&state, &caller).await;
    Ok(Json(Accepted {
        accepted: true,
        detail: Some("removed from the library; archived messages are kept".to_string()),
        job_id: None,
    }))
}

#[cfg(test)]
mod tests;
