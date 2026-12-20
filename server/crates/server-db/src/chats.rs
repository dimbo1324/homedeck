//! `chats` and `library_entries`: the sources and the owner's settings for them.

use async_trait::async_trait;
use jiff::Timestamp;
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};

use crate::{Result, opt_from_db};

#[derive(Debug, Clone, FromRow)]
pub struct ChatRow {
    pub chat_id: i64,
    pub title: Option<String>,
    pub username: Option<String>,
    pub kind: Option<String>,
    pub folder: Option<String>,
    pub enabled: bool,
    pub local_only: bool,
    pub lang_hint: Option<String>,
    pub tags: Vec<String>,
    pub message_count: i64,
    pub first_at: Option<jiff_sqlx::Timestamp>,
    pub last_at: Option<jiff_sqlx::Timestamp>,
}

impl ChatRow {
    pub fn first(&self) -> Option<Timestamp> {
        opt_from_db(self.first_at)
    }
    pub fn last(&self) -> Option<Timestamp> {
        opt_from_db(self.last_at)
    }
    pub fn display_title(&self) -> String {
        self.title
            .clone()
            .or_else(|| self.username.as_ref().map(|u| format!("@{u}")))
            .unwrap_or_else(|| self.chat_id.to_string())
    }
}

const CHAT_COLUMNS: &str = "chat_id, title, username, kind, folder, enabled, local_only, lang_hint, tags, \
     message_count, first_at, last_at";

pub async fn all(pool: &PgPool) -> Result<Vec<ChatRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CHAT_COLUMNS} FROM chats ORDER BY title NULLS LAST, chat_id"
    )))
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &PgPool, chat_id: i64) -> Result<Option<ChatRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CHAT_COLUMNS} FROM chats WHERE chat_id = $1"
    )))
    .bind(chat_id)
    .fetch_optional(pool)
    .await?)
}

/// Chat ids carrying any of `tags`.
pub async fn ids_with_tags(pool: &PgPool, tags: &[String]) -> Result<Vec<i64>> {
    let rows: Vec<(i64,)> = sqlx::query_as("SELECT chat_id FROM chats WHERE tags && $1")
        .bind(tags)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// What the archive says about a chat: written by the indexer, never touching the owner's
/// own settings (`local_only`, `tags`, `lang_hint`, `enabled`).
#[derive(Debug, Clone)]
pub struct ArchiveChat {
    pub chat_id: i64,
    pub title: Option<String>,
    pub username: Option<String>,
    pub kind: Option<String>,
    pub folder: String,
}

pub async fn upsert_from_archive(pool: &PgPool, chat: &ArchiveChat) -> Result<()> {
    sqlx::query(
        "INSERT INTO chats (chat_id, title, username, kind, folder) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (chat_id) DO UPDATE SET
            title = COALESCE(EXCLUDED.title, chats.title),
            username = COALESCE(EXCLUDED.username, chats.username),
            kind = COALESCE(EXCLUDED.kind, chats.kind),
            folder = EXCLUDED.folder,
            updated_at = now()",
    )
    .bind(chat.chat_id)
    .bind(&chat.title)
    .bind(&chat.username)
    .bind(&chat.kind)
    .bind(&chat.folder)
    .execute(pool)
    .await?;
    // A library entry already resolved to this chat carries the owner's settings over.
    sqlx::query(
        "UPDATE chats c SET local_only = l.local_only, tags = l.tags,
                lang_hint = COALESCE(l.lang_hint, c.lang_hint), updated_at = now()
         FROM library_entries l
         WHERE l.chat_id = c.chat_id AND c.chat_id = $1
           AND (c.local_only, c.tags, c.lang_hint) IS DISTINCT FROM (l.local_only, l.tags, COALESCE(l.lang_hint, c.lang_hint))",
    )
    .bind(chat.chat_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Refreshes the counters the indexer maintains.
pub async fn refresh_counters(pool: &PgPool, chat_id: i64) -> Result<()> {
    sqlx::query(
        "UPDATE chats SET
            message_count = s.n, first_at = s.first_at, last_at = s.last_at, updated_at = now()
         FROM (SELECT count(*) AS n, min(date) AS first_at, max(date) AS last_at
               FROM messages WHERE chat_id = $1 AND deleted_at IS NULL) s
         WHERE chats.chat_id = $1",
    )
    .bind(chat_id)
    .execute(pool)
    .await?;
    Ok(())
}

// ------------------------------------------------------------------- library entries

/// The key a reference is stored under: sha256 of its normalised form, so the database can
/// find an entry without holding an invitation hash.
pub fn ref_key(reference: &str) -> String {
    let normalized = normalize_reference(reference);
    hex::encode(Sha256::digest(normalized.as_bytes()))
}

/// `@Name`, `t.me/name`, `https://t.me/name/` all become `name`; an invitation link keeps
/// its hash (case matters there); a number stays a number.
pub fn normalize_reference(reference: &str) -> String {
    let trimmed = reference.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let path = without_scheme
        .strip_prefix("t.me/")
        .or_else(|| without_scheme.strip_prefix("telegram.me/"))
        .unwrap_or(without_scheme);
    let path = path.trim_end_matches('/');
    if let Some(hash) = path
        .strip_prefix('+')
        .or_else(|| path.strip_prefix("joinchat/"))
    {
        return format!("+{hash}");
    }
    path.trim_start_matches('@').to_ascii_lowercase()
}

/// The reference as it may be shown or stored: an invitation hash becomes `+…`.
pub fn display_reference(reference: &str) -> String {
    let normalized = normalize_reference(reference);
    if normalized.starts_with('+') {
        "https://t.me/+…".to_string()
    } else if normalized.chars().all(|c| c.is_ascii_digit() || c == '-') {
        normalized
    } else {
        format!("@{normalized}")
    }
}

pub fn is_invitation(reference: &str) -> bool {
    normalize_reference(reference).starts_with('+')
}

#[derive(Debug, Clone, FromRow)]
pub struct LibraryRow {
    pub ref_key: String,
    pub ref_display: String,
    pub name: Option<String>,
    pub chat_id: Option<i64>,
    pub local_only: bool,
    pub tags: Vec<String>,
    pub lang_hint: Option<String>,
    pub resolution: Option<String>,
}

pub async fn library(pool: &PgPool) -> Result<Vec<LibraryRow>> {
    Ok(sqlx::query_as(
        "SELECT ref_key, ref_display, name, chat_id, local_only, tags, lang_hint, resolution
         FROM library_entries ORDER BY added_at",
    )
    .fetch_all(pool)
    .await?)
}

pub struct NewLibraryEntry<'a> {
    pub reference: &'a str,
    pub name: Option<&'a str>,
    pub local_only: bool,
    pub tags: &'a [String],
    pub lang_hint: Option<&'a str>,
    pub added_by: &'a str,
}

pub async fn insert_library_entry(pool: &PgPool, entry: &NewLibraryEntry<'_>) -> Result<String> {
    let key = ref_key(entry.reference);
    sqlx::query(
        "INSERT INTO library_entries (ref_key, ref_display, name, local_only, tags, lang_hint, added_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (ref_key) DO UPDATE SET
            name = COALESCE(EXCLUDED.name, library_entries.name),
            local_only = EXCLUDED.local_only, tags = EXCLUDED.tags,
            lang_hint = COALESCE(EXCLUDED.lang_hint, library_entries.lang_hint),
            updated_at = now()",
    )
    .bind(&key)
    .bind(display_reference(entry.reference))
    .bind(entry.name)
    .bind(entry.local_only)
    .bind(entry.tags)
    .bind(entry.lang_hint)
    .bind(entry.added_by)
    .execute(pool)
    .await?;
    Ok(key)
}

/// Records what the collector resolved a reference to, and carries the owner's settings
/// onto the chat row.
pub async fn resolve_library_entry(
    pool: &PgPool,
    ref_key: &str,
    chat_id: Option<i64>,
    resolution: &str,
) -> Result<()> {
    sqlx::query(
        "UPDATE library_entries SET chat_id = COALESCE($2, chat_id), resolution = $3, updated_at = now()
         WHERE ref_key = $1",
    )
    .bind(ref_key)
    .bind(chat_id)
    .bind(resolution)
    .execute(pool)
    .await?;
    if let Some(chat_id) = chat_id {
        sqlx::query(
            "INSERT INTO chats (chat_id, local_only, tags, lang_hint)
             SELECT $1, local_only, tags, lang_hint FROM library_entries WHERE ref_key = $2
             ON CONFLICT (chat_id) DO UPDATE SET
                local_only = EXCLUDED.local_only, tags = EXCLUDED.tags,
                lang_hint = COALESCE(EXCLUDED.lang_hint, chats.lang_hint), updated_at = now()",
        )
        .bind(chat_id)
        .bind(ref_key)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub async fn delete_library_entry(pool: &PgPool, ref_key: &str) -> Result<bool> {
    Ok(
        sqlx::query("DELETE FROM library_entries WHERE ref_key = $1")
            .bind(ref_key)
            .execute(pool)
            .await?
            .rows_affected()
            == 1,
    )
}

/// Applies the owner's settings to an entry and to its chat in one transaction, so that
/// `local_only` is never true on one and false on the other.
pub async fn update_settings(
    pool: &PgPool,
    ref_key: &str,
    chat_id: Option<i64>,
    local_only: Option<bool>,
    tags: Option<&[String]>,
    lang_hint: Option<&str>,
    enabled: Option<bool>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE library_entries SET
            local_only = COALESCE($2, local_only), tags = COALESCE($3, tags),
            lang_hint = COALESCE($4, lang_hint), updated_at = now()
         WHERE ref_key = $1",
    )
    .bind(ref_key)
    .bind(local_only)
    .bind(tags)
    .bind(lang_hint)
    .execute(&mut *tx)
    .await?;
    if let Some(chat_id) = chat_id {
        sqlx::query(
            "UPDATE chats SET
                local_only = COALESCE($2, local_only), tags = COALESCE($3, tags),
                lang_hint = COALESCE($4, lang_hint), enabled = COALESCE($5, enabled), updated_at = now()
             WHERE chat_id = $1",
        )
        .bind(chat_id)
        .bind(local_only)
        .bind(tags)
        .bind(lang_hint)
        .bind(enabled)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

// ------------------------------------------------------------------- privacy lookup

/// The database side of [`server_common::privacy::LocalOnlyLookup`]. A chat the database
/// does not know yet is treated as local only: its settings may not have arrived, and the
/// safe mistake is a slower local answer.
pub struct PgLocalOnly(pub PgPool);

#[async_trait]
impl server_common::privacy::LocalOnlyLookup for PgLocalOnly {
    async fn any_local_only(&self, chat_ids: &[i64]) -> server_common::Result<bool> {
        let (known, local): (i64, i64) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE local_only) FROM chats WHERE chat_id = ANY($1)",
        )
        .bind(chat_ids)
        .fetch_one(&self.0)
        .await
        .map_err(|error| server_common::CommonError::Privacy(error.to_string()))?;
        let distinct = {
            let mut ids = chat_ids.to_vec();
            ids.sort_unstable();
            ids.dedup();
            i64::try_from(ids.len()).unwrap_or(i64::MAX)
        };
        Ok(local > 0 || known < distinct)
    }

    async fn any_local_only_anywhere(&self) -> server_common::Result<bool> {
        let (exists,): (bool,) =
            sqlx::query_as("SELECT EXISTS (SELECT 1 FROM chats WHERE local_only)")
                .fetch_one(&self.0)
                .await
                .map_err(|error| server_common::CommonError::Privacy(error.to_string()))?;
        Ok(exists)
    }
}

#[cfg(test)]
mod tests;
