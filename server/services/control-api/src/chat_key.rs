//! Resolves the `{key}` of a chat route: a chat id, a `chats.toml` reference or a library name.

use homedeck_chats::library::ChatEntry;
use server_db::chats;
use sqlx::PgPool;

use crate::failure::ApiFailure;
use crate::input::clean_reference;
use crate::library_sync;
use crate::state::AppState;

#[derive(Debug, Clone)]
pub(crate) struct ChatTarget {
    pub(crate) chat_id: Option<i64>,
    /// The library entry as written in `chats.toml`; `None` for a chat the archive holds that
    /// the library no longer lists.
    pub(crate) entry: Option<ChatEntry>,
    pub(crate) ref_key: Option<String>,
}

impl ChatTarget {
    pub(crate) fn require_chat_id(&self) -> Result<i64, ApiFailure> {
        self.chat_id
            .ok_or_else(|| ApiFailure::conflict("the collector has not resolved this chat yet"))
    }

    pub(crate) fn require_entry(&self) -> Result<&ChatEntry, ApiFailure> {
        self.entry
            .as_ref()
            .ok_or_else(|| ApiFailure::conflict("the chat is not in chats.toml"))
    }
}

pub(crate) async fn resolve(state: &AppState, key: &str) -> Result<ChatTarget, ApiFailure> {
    let key = clean_reference(key)?;
    let library = match library_sync::load(state.env.paths.chats_toml()).await {
        Ok(library) => library,
        Err(message) => {
            tracing::warn!(%message, "chats.toml could not be read while resolving a key");
            Default::default()
        }
    };
    let rows = chats::library(&state.pool).await?;

    if let Ok(chat_id) = key.parse::<i64>() {
        let known = chats::get(&state.pool, chat_id).await?.is_some();
        let row = rows.iter().find(|row| row.chat_id == Some(chat_id));
        if !known && row.is_none() {
            return Err(ApiFailure::not_found("no chat with that id"));
        }
        let ref_key = row.map(|row| row.ref_key.clone());
        let entry = ref_key.as_ref().and_then(|wanted| {
            library
                .entries
                .iter()
                .find(|entry| &chats::ref_key(&entry.reference) == wanted)
                .cloned()
        });
        return Ok(ChatTarget {
            chat_id: Some(chat_id),
            entry,
            ref_key,
        });
    }

    if let Some(entry) = library.find(&key) {
        let ref_key = chats::ref_key(&entry.reference);
        let chat_id = rows
            .iter()
            .find(|row| row.ref_key == ref_key)
            .and_then(|row| row.chat_id);
        return Ok(ChatTarget {
            chat_id,
            entry: Some(entry.clone()),
            ref_key: Some(ref_key),
        });
    }

    match archive_chat_by_name(&state.pool, &key).await? {
        Some(chat_id) => Ok(ChatTarget {
            chat_id: Some(chat_id),
            entry: None,
            ref_key: rows
                .iter()
                .find(|row| row.chat_id == Some(chat_id))
                .map(|row| row.ref_key.clone()),
        }),
        None => Err(ApiFailure::not_found("no chat matches that key")),
    }
}

/// A chat of the archive by username or title, when exactly one matches.
async fn archive_chat_by_name(pool: &PgPool, key: &str) -> Result<Option<i64>, ApiFailure> {
    let name = key.trim_start_matches('@');
    let rows: Vec<(i64,)> = sqlx::query_as(
        "SELECT chat_id FROM chats WHERE lower(username) = lower($1) OR lower(title) = lower($1) LIMIT 2",
    )
    .bind(name)
    .fetch_all(pool)
    .await?;
    Ok(match rows.as_slice() {
        [(chat_id,)] => Some(*chat_id),
        _ => None,
    })
}

/// Chat ids for a list of keys; an unknown key fails the whole request.
pub(crate) async fn resolve_many(
    state: &AppState,
    keys: &[String],
) -> Result<Vec<i64>, ApiFailure> {
    let mut ids = Vec::with_capacity(keys.len());
    for key in keys {
        let target = resolve(state, key).await?;
        let id = target.require_chat_id()?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}
