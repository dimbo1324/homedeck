//! A message row and how it is shown: the same columns and the same facts for search hits, the
//! context around a message, a thread and a citation.

use serde_json::{Value, json};
use server_common::links;
use server_common::time::display;
use sqlx::FromRow;

use crate::context::{SourceInfo, ToolContext, marker};
use crate::privacy;

pub(crate) const COLUMNS: &str = "m.chat_id, m.msg_id, m.date, m.text, m.aux_text, m.sender_id, \
    m.reply_to, m.urls, m.forwarded, m.deleted_at, m.edit_date, c.title, c.username, \
    (SELECT mm.type FROM message_media mm WHERE mm.chat_id = m.chat_id AND mm.msg_id = m.msg_id) AS media_type";

pub(crate) const FROM: &str = "FROM messages m LEFT JOIN chats c ON c.chat_id = m.chat_id";

pub(crate) const SNIPPET_CHARS: usize = 300;

#[derive(Debug, Clone, FromRow)]
pub(crate) struct MessageRow {
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: jiff_sqlx::Timestamp,
    pub text: Option<String>,
    pub aux_text: Option<String>,
    pub sender_id: Option<i64>,
    pub reply_to: Option<i64>,
    pub urls: Option<Vec<String>>,
    pub forwarded: bool,
    pub deleted_at: Option<jiff_sqlx::Timestamp>,
    pub edit_date: Option<jiff_sqlx::Timestamp>,
    pub title: Option<String>,
    pub username: Option<String>,
    pub media_type: Option<String>,
}

impl MessageRow {
    pub(crate) fn timestamp(&self) -> jiff::Timestamp {
        server_db::from_db(self.date)
    }

    pub(crate) fn chat_title(&self) -> String {
        match (&self.title, &self.username) {
            (Some(title), _) if !title.trim().is_empty() => privacy::label(title),
            (_, Some(username)) => format!("@{}", username.trim_start_matches('@')),
            _ => self.chat_id.to_string(),
        }
    }

    pub(crate) fn kind(&self) -> &str {
        match self.media_type.as_deref() {
            Some("voice" | "video_note" | "audio") => "voice",
            Some(other) => other,
            None if self.urls.as_ref().is_some_and(|urls| !urls.is_empty()) => "link",
            None => "text",
        }
    }

    /// The link and whether anyone can open it: a member link is for the owner only.
    pub(crate) fn link(&self) -> (String, bool) {
        match links::public_message_link(self.username.as_deref(), self.msg_id) {
            Some(link) => (link, true),
            None => (
                links::member_message_link(self.chat_id, self.username.as_deref(), self.msg_id),
                false,
            ),
        }
    }

    pub(crate) fn body(&self) -> &str {
        match self.text.as_deref() {
            Some(text) if !text.trim().is_empty() => text,
            _ => self.aux_text.as_deref().unwrap_or(""),
        }
    }

    pub(crate) fn source(&self, snippet: &str) -> SourceInfo {
        SourceInfo {
            chat_id: self.chat_id,
            msg_id: self.msg_id,
            chat_title: self.chat_title(),
            date: self.timestamp(),
            link: Some(self.link().0),
            snippet: privacy::clip(snippet, SNIPPET_CHARS).0,
        }
    }
}

/// A message as a line of a context or a thread: its facts and its text, one line.
pub(crate) fn message_json(
    ctx: &ToolContext,
    row: &MessageRow,
    marked: bool,
) -> (Value, SourceInfo) {
    let max_chars = ctx.env.config.search.max_chars_per_result;
    let text = privacy::line(row.body(), max_chars);
    let (link, public) = row.link();
    let date = row.timestamp();
    let mut item = json!({
        "ref": marker(row.chat_id, row.msg_id),
        "chat_id": row.chat_id,
        "chat_title": row.chat_title(),
        "msg_id": row.msg_id,
        "date": date,
        "date_local": display(date, &ctx.env.zone),
        "author": ctx.alias_of(row.sender_id),
        "kind": row.kind(),
        "text": text,
        "link": link,
        "link_public": public,
    });
    let map = item.as_object_mut();
    if let Some(map) = map {
        if let Some(reply) = row.reply_to {
            map.insert("reply_to".to_string(), json!(reply));
        }
        if row.forwarded {
            map.insert("forwarded".to_string(), json!(true));
        }
        if row.edit_date.is_some() {
            map.insert("edited".to_string(), json!(true));
        }
        if row.deleted_at.is_some() {
            map.insert("deleted".to_string(), json!(true));
        }
        if marked {
            map.insert("this_message".to_string(), json!(true));
        }
    }
    let source = row.source(&text);
    (item, source)
}

/// The rows of these messages, by `(chat_id, msg_id)`; a message that is gone is missing.
pub(crate) async fn fetch_messages(
    pool: &server_db::PgPool,
    keys: &[(i64, i64)],
) -> crate::error::Result<std::collections::HashMap<(i64, i64), MessageRow>> {
    if keys.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let chat_ids: Vec<i64> = keys.iter().map(|key| key.0).collect();
    let msg_ids: Vec<i64> = keys.iter().map(|key| key.1).collect();
    let sql = format!(
        "SELECT {COLUMNS} FROM unnest($1::bigint[], $2::bigint[]) AS k(chat_id, msg_id) \
         JOIN messages m ON m.chat_id = k.chat_id AND m.msg_id = k.msg_id \
         LEFT JOIN chats c ON c.chat_id = m.chat_id"
    );
    let rows: Vec<MessageRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(chat_ids)
        .bind(msg_ids)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| ((row.chat_id, row.msg_id), row))
        .collect())
}

#[cfg(test)]
mod tests;
