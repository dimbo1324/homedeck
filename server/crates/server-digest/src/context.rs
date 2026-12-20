//! What the model reads about an item: the central messages with their media texts and link
//! titles, and what a reply may link to or must not repeat.

use std::collections::{HashMap, HashSet};

use server_common::links::public_message_link;
use sqlx::PgPool;

use crate::error::Result;
use crate::guard;
use crate::profile::MemberId;

const TEXT_CHARS: usize = 600;
const EXTRA_CHARS: usize = 300;
const PROMPT_CHARS: usize = 14_000;

#[derive(Debug, Clone)]
pub(crate) struct Member {
    pub id: MemberId,
    pub text: String,
    pub extras: Vec<String>,
    pub public_link: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct ItemContext {
    pub members: Vec<Member>,
    pub allowed_links: HashSet<String>,
    pub private_grams: HashSet<String>,
}

#[derive(sqlx::FromRow)]
struct MessageRow {
    chat_id: i64,
    msg_id: i64,
    text: Option<String>,
    media_text: Option<String>,
    description: Option<String>,
}

#[derive(sqlx::FromRow)]
struct LinkRow {
    chat_id: i64,
    msg_id: i64,
    title: Option<String>,
    summary: Option<String>,
}

pub(crate) async fn load(pool: &PgPool, ids: &[MemberId]) -> Result<ItemContext> {
    if ids.is_empty() {
        return Ok(ItemContext::default());
    }
    let chats: Vec<i64> = ids.iter().map(|(chat, _)| *chat).collect();
    let msgs: Vec<i64> = ids.iter().map(|(_, msg)| *msg).collect();

    let usernames: HashMap<i64, Option<String>> = sqlx::query_as::<_, (i64, Option<String>)>(
        "SELECT chat_id, username FROM chats WHERE chat_id = ANY($1)",
    )
    .bind(&chats)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();

    let messages: Vec<MessageRow> = sqlx::query_as(
        "SELECT m.chat_id, m.msg_id, m.text, mm.text AS media_text, mm.description
         FROM unnest($1::int8[], $2::int8[]) AS q(chat_id, msg_id)
         JOIN messages m ON m.chat_id = q.chat_id AND m.msg_id = q.msg_id
         LEFT JOIN message_media mm ON mm.chat_id = m.chat_id AND mm.msg_id = m.msg_id
         WHERE m.deleted_at IS NULL",
    )
    .bind(&chats)
    .bind(&msgs)
    .fetch_all(pool)
    .await?;
    let links: Vec<LinkRow> = sqlx::query_as(
        "SELECT ml.chat_id, ml.msg_id, l.title, l.summary
         FROM unnest($1::int8[], $2::int8[]) AS q(chat_id, msg_id)
         JOIN message_links ml ON ml.chat_id = q.chat_id AND ml.msg_id = q.msg_id
         JOIN links l ON l.url_hash = ml.url_hash
         WHERE l.status = 'ok'",
    )
    .bind(&chats)
    .bind(&msgs)
    .fetch_all(pool)
    .await?;

    let mut by_id: HashMap<MemberId, MessageRow> = messages
        .into_iter()
        .map(|row| ((row.chat_id, row.msg_id), row))
        .collect();
    let mut link_notes: HashMap<MemberId, Vec<String>> = HashMap::new();
    for row in links {
        let note = [row.title, row.summary]
            .into_iter()
            .flatten()
            .map(|part| guard::clip(&part, EXTRA_CHARS))
            .collect::<Vec<_>>()
            .join(" — ");
        if !note.is_empty() {
            link_notes
                .entry((row.chat_id, row.msg_id))
                .or_default()
                .push(format!("page: {note}"));
        }
    }

    let mut context = ItemContext::default();
    for id in ids {
        let Some(row) = by_id.remove(id) else {
            continue;
        };
        let mut extras = Vec::new();
        if let Some(text) = row.media_text.as_deref().filter(|t| !t.trim().is_empty()) {
            extras.push(format!("media text: {}", guard::clip(text, EXTRA_CHARS)));
        }
        if let Some(text) = row.description.as_deref().filter(|t| !t.trim().is_empty()) {
            extras.push(format!("picture: {}", guard::clip(text, EXTRA_CHARS)));
        }
        extras.extend(link_notes.remove(id).unwrap_or_default());
        let text = row
            .text
            .as_deref()
            .map(|t| guard::clip(t.trim(), TEXT_CHARS))
            .unwrap_or_default();
        if text.is_empty() && extras.is_empty() {
            continue;
        }
        let username = usernames.get(&row.chat_id).and_then(|name| name.as_deref());
        let public_link = public_message_link(username, row.msg_id);
        let private = public_link.is_none();
        if let Some(link) = &public_link {
            context.allowed_links.insert(link.clone());
        }
        if private {
            context.private_grams.extend(guard::grams(&text));
            for extra in &extras {
                context.private_grams.extend(guard::grams(extra));
            }
        }
        context.members.push(Member {
            id: *id,
            text,
            extras,
            public_link,
        });
    }
    Ok(context)
}

/// The members as numbered lines for the prompt, within a size budget.
pub(crate) fn render(context: &ItemContext) -> String {
    let mut out = String::new();
    for (index, member) in context.members.iter().enumerate() {
        let mut line = format!("[{}] {}", index + 1, member.text.replace('\n', " "));
        for extra in &member.extras {
            line.push_str(&format!(" ({extra})"));
        }
        if let Some(link) = &member.public_link {
            line.push_str(&format!(" (url: {link})"));
        }
        if out.chars().count() + line.chars().count() > PROMPT_CHARS {
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests;
