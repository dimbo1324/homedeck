//! Keeping `topic_hits` in step with `topics.toml`.
//!
//! The hash of the file (and, when a topic names chats, of the chats' titles) is stored in
//! `meta`. A writer given another hash than the stored one evaluates every message again, in
//! steps of [`CHUNK_ROWS`], and stores the hash last, so a pass that stops half-way is redone
//! from the start. Until the writer is given its topics, a changed text makes the stored hash
//! void rather than leaving a stale answer.

use std::collections::HashMap;

use homedeck_core::CancellationToken;
use rusqlite::params;
use serde_json::json;

use super::reader::ChatChoice;
use super::writer::IndexWriter;
use crate::error::Result;
use crate::hash::fnv64;
use crate::topics::TopicSet;

const CHUNK_ROWS: i64 = 5000;
pub(super) const HASH_KEY: &str = "topics_hash";
pub(super) const LIST_KEY: &str = "topics";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopicRefresh {
    /// The stored hits already belong to this file.
    Unchanged,
    Recomputed,
    /// Stopped between two steps; the next call starts again.
    Cancelled,
}

fn chats_of(writer: &IndexWriter) -> Result<Vec<ChatChoice>> {
    let mut statement = writer.conn.prepare(
        "SELECT chat_id, title, username, folder FROM chats ORDER BY chat_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(ChatChoice {
            chat_id: row.get(0)?,
            title: row.get(1)?,
            username: row.get(2)?,
            folder: row.get(3)?,
            messages: 0,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn effective_hash(topics: &TopicSet, chats: &[ChatChoice]) -> String {
    let mut hash = topics.content_hash();
    if topics.uses_chat_selectors() {
        let mut text = String::new();
        for chat in chats {
            text.push_str(&format!(
                "{}|{}|{}|{}\n",
                chat.chat_id,
                chat.title,
                chat.username.as_deref().unwrap_or_default(),
                chat.folder
            ));
        }
        hash ^= fnv64(text.as_bytes()).rotate_left(1);
    }
    format!("{hash:016x}")
}

impl IndexWriter {
    /// Hands the writer the topics to judge new and changed messages by, and brings the stored
    /// hits up to date when they were made for other topics. Call it before a pass, every
    /// time, since the file may have changed since the last one.
    pub fn set_topics(
        &mut self,
        topics: TopicSet,
        cancel: &CancellationToken,
    ) -> Result<TopicRefresh> {
        let chats = chats_of(self)?;
        let wanted = effective_hash(&topics, &chats);
        let stored: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [HASH_KEY], |row| {
                row.get(0)
            })
            .ok();
        if stored.as_deref() == Some(wanted.as_str()) {
            self.topics = Some(topics);
            return Ok(TopicRefresh::Unchanged);
        }
        {
            let tx = self.transaction()?;
            tx.execute("DELETE FROM meta WHERE key = ?1", [HASH_KEY])?;
            tx.execute("DELETE FROM topic_hits", [])?;
            tx.commit()?;
        }
        let by_chat: HashMap<i64, ChatChoice> = chats
            .into_iter()
            .map(|chat| (chat.chat_id, chat))
            .collect();
        let mut after = 0_i64;
        loop {
            if cancel.is_cancelled() {
                self.topics = Some(topics);
                return Ok(TopicRefresh::Cancelled);
            }
            let tx = self.transaction()?;
            let rows: Vec<(i64, i64, String, usize)> = tx
                .prepare_cached(
                    "SELECT id, chat_id, folded, text_len FROM messages \
                     WHERE id > ?1 ORDER BY id LIMIT ?2",
                )?
                .query_map(params![after, CHUNK_ROWS], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            let Some(last) = rows.last() else { break };
            after = last.0;
            let mut insert = tx.prepare_cached(
                "INSERT OR IGNORE INTO topic_hits (message_id, topic) VALUES (?1, ?2)",
            )?;
            for (id, chat_id, folded, text_len) in &rows {
                for topic in topics.matching(by_chat.get(chat_id), folded, *text_len) {
                    insert.execute(params![id, topic])?;
                }
            }
            drop(insert);
            tx.commit()?;
        }
        let list: Vec<_> = topics
            .defs()
            .iter()
            .map(|def| json!({ "id": def.id, "title": def.title }))
            .collect();
        let tx = self.transaction()?;
        for (key, value) in [(HASH_KEY, wanted), (LIST_KEY, json!(list).to_string())] {
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [key, value.as_str()],
            )?;
        }
        tx.commit()?;
        self.topics = Some(topics);
        Ok(TopicRefresh::Recomputed)
    }
}
