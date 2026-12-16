//! Reads about discussions and topics: a thread in order, the topics the index was built for.

use homedeck_chats::UtcSeconds;
use rusqlite::OptionalExtension;

use super::reader::{ContextMessage, IndexReader, MAX_LIMIT, select_chat};
use crate::error::Result;
use crate::query::QueryError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicInfo {
    pub id: String,
    pub title: String,
    /// Messages in the topic that are not deleted; `0` where it was not counted.
    pub messages: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub chat_id: i64,
    pub chat_title: String,
    /// The `msg_id` of the earliest message of the discussion.
    pub thread_id: i64,
    /// Messages in the discussion, not only those returned.
    pub total: u64,
    pub messages: Vec<ContextMessage>,
}

impl IndexReader {
    /// The topics the index holds hits for, without counts.
    pub(crate) fn topic_list(&self) -> Result<Vec<TopicInfo>> {
        let stored: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'topics'", [], |row| {
                row.get(0)
            })
            .optional()?;
        let list: Vec<serde_json::Value> = stored
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Ok(list
            .iter()
            .filter_map(|item| {
                let id = item["id"].as_str()?.to_string();
                Some(TopicInfo {
                    title: item["title"].as_str().unwrap_or(&id).to_string(),
                    id,
                    messages: 0,
                })
            })
            .collect())
    }

    /// The topics with how many messages each holds.
    pub fn topics(&self) -> Result<Vec<TopicInfo>> {
        let mut topics = self.topic_list()?;
        let mut statement = self.conn.prepare_cached(
            "SELECT t.topic, COUNT(*) FROM topic_hits t JOIN messages m ON m.id = t.message_id \
             WHERE m.deleted = 0 AND m.service IS NULL GROUP BY t.topic",
        )?;
        let counts = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))
        })?;
        for count in counts {
            let (id, messages) = count?;
            if let Some(topic) = topics.iter_mut().find(|topic| topic.id == id) {
                topic.messages = messages;
            }
        }
        Ok(topics)
    }

    /// The discussion a message belongs to, oldest first, `limit` messages from `offset` on;
    /// `None` when the index does not know the message.
    pub fn thread(
        &self,
        chat: &str,
        msg_id: i64,
        limit: u32,
        offset: u32,
    ) -> Result<Option<Thread>> {
        let chats = self.chats()?;
        let chat_id =
            select_chat(&chats, chat).map_err(|message| QueryError::new(message, None))?;
        let thread_id: Option<Option<i64>> = self
            .conn
            .query_row(
                "SELECT thread_id FROM messages WHERE chat_id = ?1 AND msg_id = ?2",
                [chat_id, msg_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(thread_id) = thread_id else {
            return Ok(None);
        };
        let thread_id = thread_id.unwrap_or(msg_id);
        let total = self.conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat_id = ?1 AND thread_id = ?2 \
             AND service IS NULL",
            [chat_id, thread_id],
            |row| row.get::<_, u64>(0),
        )?;
        let mut statement = self.conn.prepare_cached(
            "SELECT msg_id, date, text, edited, deleted, sender_id, reply_to FROM messages \
             WHERE chat_id = ?1 AND thread_id = ?2 AND service IS NULL \
             ORDER BY msg_id LIMIT ?3 OFFSET ?4",
        )?;
        let rows = statement.query_map(
            [
                chat_id,
                thread_id,
                i64::from(limit.min(MAX_LIMIT)),
                i64::from(offset),
            ],
            |row| {
                let found: i64 = row.get(0)?;
                Ok(ContextMessage {
                    msg_id: found,
                    date: UtcSeconds(row.get(1)?),
                    text: row.get(2)?,
                    edited: row.get(3)?,
                    deleted: row.get(4)?,
                    sender_id: row.get(5)?,
                    reply_to: row.get(6)?,
                    is_target: found == msg_id,
                })
            },
        )?;
        let messages: Vec<ContextMessage> = rows.collect::<rusqlite::Result<_>>()?;
        let chat_title = chats
            .into_iter()
            .find(|choice| choice.chat_id == chat_id)
            .map(|choice| choice.title)
            .unwrap_or_default();
        Ok(Some(Thread {
            chat_id,
            chat_title,
            thread_id,
            total: if total == 0 { 1 } else { total },
            messages,
        }))
    }
}
