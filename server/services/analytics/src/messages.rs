use jiff::Timestamp;
use sqlx::PgPool;

use crate::error::Result;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MessageRow {
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: jiff_sqlx::Timestamp,
    pub text: Option<String>,
    pub sender_id: Option<i64>,
    pub reply_to: Option<i64>,
    pub topic_id: Option<i64>,
    pub thread_id: Option<i64>,
    pub service: Option<String>,
    pub text_hash: Option<i64>,
    pub simhash: Option<i64>,
    pub views: Option<i32>,
    pub forwards: Option<i32>,
    pub reactions_total: Option<i32>,
    pub deleted_at: Option<jiff_sqlx::Timestamp>,
}

impl MessageRow {
    pub fn at(&self) -> Timestamp {
        self.date.to_jiff()
    }

    /// A service message, or one that has been deleted, takes no part in duplicates,
    /// discussions or counters.
    pub fn is_countable(&self) -> bool {
        self.service.is_none() && self.deleted_at.is_none()
    }
}

const COLUMNS: &str = "chat_id, msg_id, date, text, sender_id, reply_to, topic_id, thread_id, service, \
     text_hash, simhash, views, forwards, reactions_total, deleted_at";

/// With the message's date the query is pruned to one monthly partition.
pub async fn fetch(
    pool: &PgPool,
    chat_id: i64,
    msg_id: i64,
    date: Option<Timestamp>,
) -> Result<Option<MessageRow>> {
    let row = match date {
        Some(date) => {
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT {COLUMNS} FROM messages WHERE chat_id = $1 AND msg_id = $2 AND date = $3"
            )))
            .bind(chat_id)
            .bind(msg_id)
            .bind(server_db::to_db(date))
            .fetch_optional(pool)
            .await?
        }
        None => {
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT {COLUMNS} FROM messages WHERE chat_id = $1 AND msg_id = $2 ORDER BY date LIMIT 1"
            )))
            .bind(chat_id)
            .bind(msg_id)
            .fetch_optional(pool)
            .await?
        }
    };
    Ok(row)
}
