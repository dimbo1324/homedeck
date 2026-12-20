//! Discussions (spec §6.8), assigned one message at a time with the semantics of
//! `homedeck-knowledge`'s `threads.rs`: a reply joins the message it answers, all messages
//! of a forum topic are one discussion, and a message with neither joins the one before it
//! in the chat when the same sender wrote that one at most three minutes earlier. A
//! discussion's id is the id of its earliest message; service messages stand alone.
//!
//! Beyond the desktop's in-order attachment, replies that arrived before the message they
//! answer are pulled in too, so late history converges on the same discussions.

use sqlx::PgConnection;

use crate::error::Result;
use crate::messages::MessageRow;

pub const THREAD_GAP_SECONDS: i64 = 3 * 60;

#[derive(sqlx::FromRow)]
struct Previous {
    sender_id: Option<i64>,
    date: jiff_sqlx::Timestamp,
    root: i64,
}

fn same_conversation(previous: &Previous, row: &MessageRow) -> bool {
    previous.sender_id.is_some()
        && previous.sender_id == row.sender_id
        && (row.at().as_second() - previous.date.to_jiff().as_second()).abs() <= THREAD_GAP_SECONDS
}

pub async fn assign(conn: &mut PgConnection, row: &MessageRow) -> Result<()> {
    if row.deleted_at.is_some() {
        return Ok(());
    }
    if row.service.is_some() {
        sqlx::query(
            "UPDATE messages SET thread_id = msg_id
             WHERE chat_id = $1 AND msg_id = $2 AND date = $3 AND thread_id IS DISTINCT FROM msg_id",
        )
        .bind(row.chat_id)
        .bind(row.msg_id)
        .bind(row.date)
        .execute(&mut *conn)
        .await?;
        return Ok(());
    }

    let mut roots = vec![row.msg_id];
    roots.extend(row.thread_id);
    if let Some(parent) = row.reply_to {
        roots.extend(root_of(conn, row.chat_id, parent).await?);
    }
    if let Some(topic) = row.topic_id {
        roots.extend(topic_root(conn, row.chat_id, topic, row.msg_id).await?);
    }
    if row.reply_to.is_none() && row.topic_id.is_none() {
        let before: Option<Previous> = sqlx::query_as(
            "SELECT sender_id, date, COALESCE(thread_id, msg_id) AS root FROM messages
             WHERE chat_id = $1 AND msg_id < $2 AND service IS NULL
             ORDER BY msg_id DESC LIMIT 1",
        )
        .bind(row.chat_id)
        .bind(row.msg_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(before) = before
            && same_conversation(&before, row)
        {
            roots.push(before.root);
        }
    }
    let children: Vec<(i64,)> = sqlx::query_as(
        "SELECT DISTINCT COALESCE(thread_id, msg_id) FROM messages
         WHERE chat_id = $1 AND reply_to = $2 AND service IS NULL",
    )
    .bind(row.chat_id)
    .bind(row.msg_id)
    .fetch_all(&mut *conn)
    .await?;
    roots.extend(children.into_iter().map(|(root,)| root));

    let root = roots.iter().copied().min().unwrap_or(row.msg_id);
    roots.sort_unstable();
    roots.dedup();
    let mut merged = false;
    for old in roots.into_iter().filter(|old| *old != root) {
        merged |= relabel(conn, row.chat_id, old, root).await?;
    }

    sqlx::query(
        "UPDATE messages SET thread_id = $4
         WHERE chat_id = $1 AND msg_id = $2 AND date = $3 AND thread_id IS DISTINCT FROM $4",
    )
    .bind(row.chat_id)
    .bind(row.msg_id)
    .bind(row.date)
    .bind(root)
    .execute(&mut *conn)
    .await?;

    let previous_thread: Option<(i64,)> =
        sqlx::query_as("SELECT thread_id FROM thread_members WHERE chat_id = $1 AND msg_id = $2")
            .bind(row.chat_id)
            .bind(row.msg_id)
            .fetch_optional(&mut *conn)
            .await?;
    let change: Option<(bool,)> = sqlx::query_as(
        "INSERT INTO thread_members (chat_id, thread_id, msg_id) VALUES ($1, $2, $3)
         ON CONFLICT (chat_id, msg_id) DO UPDATE SET thread_id = EXCLUDED.thread_id
            WHERE thread_members.thread_id <> EXCLUDED.thread_id
         RETURNING (xmax = 0)",
    )
    .bind(row.chat_id)
    .bind(root)
    .bind(row.msg_id)
    .fetch_optional(&mut *conn)
    .await?;

    match change {
        _ if merged => refresh(conn, row.chat_id, root).await?,
        Some((true,)) => {
            if !append(conn, row, root).await? {
                refresh(conn, row.chat_id, root).await?;
            }
        }
        Some((false,)) => refresh(conn, row.chat_id, root).await?,
        None => {}
    }
    if let Some((old,)) = previous_thread
        && old != root
    {
        refresh(conn, row.chat_id, old).await?;
    }
    Ok(())
}

/// Deleted messages leave the discussion's counts but keep their `thread_id`, so the replies
/// to them stay in the discussion.
pub async fn remove(conn: &mut PgConnection, chat_id: i64, msg_ids: &[i64]) -> Result<()> {
    for msg_id in msg_ids {
        let removed: Option<(i64,)> = sqlx::query_as(
            "DELETE FROM thread_members WHERE chat_id = $1 AND msg_id = $2 RETURNING thread_id",
        )
        .bind(chat_id)
        .bind(msg_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some((thread_id,)) = removed {
            refresh(conn, chat_id, thread_id).await?;
        }
    }
    Ok(())
}

async fn root_of(conn: &mut PgConnection, chat_id: i64, msg_id: i64) -> Result<Option<i64>> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT COALESCE(thread_id, msg_id) FROM messages WHERE chat_id = $1 AND msg_id = $2 ORDER BY date LIMIT 1",
    )
    .bind(chat_id)
    .bind(msg_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|(root,)| root))
}

async fn topic_root(
    conn: &mut PgConnection,
    chat_id: i64,
    topic_id: i64,
    msg_id: i64,
) -> Result<Option<i64>> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT COALESCE(thread_id, msg_id) FROM messages
         WHERE chat_id = $1 AND topic_id = $2 AND msg_id <> $3 AND service IS NULL
         ORDER BY msg_id LIMIT 1",
    )
    .bind(chat_id)
    .bind(topic_id)
    .bind(msg_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|(root,)| root))
}

/// Moves everything of discussion `old` into `root`. The message whose own id is `old` may
/// not carry a `thread_id` yet, so it is matched by id as well.
async fn relabel(conn: &mut PgConnection, chat_id: i64, old: i64, root: i64) -> Result<bool> {
    let moved_messages = sqlx::query(
        "UPDATE messages SET thread_id = $3
         WHERE chat_id = $1 AND (thread_id = $2 OR (msg_id = $2 AND thread_id IS NULL))",
    )
    .bind(chat_id)
    .bind(old)
    .bind(root)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let moved_members = sqlx::query(
        "UPDATE thread_members SET thread_id = $3 WHERE chat_id = $1 AND thread_id = $2",
    )
    .bind(chat_id)
    .bind(old)
    .bind(root)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    sqlx::query("DELETE FROM threads WHERE chat_id = $1 AND thread_id = $2")
        .bind(chat_id)
        .bind(old)
        .execute(&mut *conn)
        .await?;
    Ok(moved_messages > 0 || moved_members > 0)
}

/// Counts a new member into an existing discussion; `false` when the discussion has no row
/// yet and must be built from its members.
async fn append(conn: &mut PgConnection, row: &MessageRow, root: i64) -> Result<bool> {
    let updated = sqlx::query(
        "UPDATE threads SET
            msg_count = msg_count + 1,
            authors = authors + CASE
                WHEN $4::bigint IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM messages WHERE chat_id = $1 AND thread_id = $2 AND sender_id = $4 AND msg_id <> $3)
                THEN 1 ELSE 0 END,
            replies = replies + $5,
            first_at = LEAST(first_at, $6),
            last_at = GREATEST(last_at, $6),
            root_msg_id = LEAST(root_msg_id, $3),
            updated_at = now()
         WHERE chat_id = $1 AND thread_id = $2",
    )
    .bind(row.chat_id)
    .bind(root)
    .bind(row.msg_id)
    .bind(row.sender_id)
    .bind(i32::from(row.reply_to.is_some()))
    .bind(row.date)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(updated == 1)
}

#[derive(sqlx::FromRow)]
struct Aggregate {
    msg_count: i64,
    authors: i64,
    replies: i64,
    root_msg_id: Option<i64>,
    first_at: Option<jiff_sqlx::Timestamp>,
    last_at: Option<jiff_sqlx::Timestamp>,
}

/// Rebuilds a discussion's row from its members; a discussion without members is deleted.
pub async fn refresh(conn: &mut PgConnection, chat_id: i64, thread_id: i64) -> Result<()> {
    let aggregate: Aggregate = sqlx::query_as(
        "SELECT count(*) AS msg_count,
                count(DISTINCT m.sender_id) AS authors,
                count(*) FILTER (WHERE m.reply_to IS NOT NULL) AS replies,
                min(m.msg_id) AS root_msg_id, min(m.date) AS first_at, max(m.date) AS last_at
         FROM thread_members t
         JOIN messages m ON m.chat_id = t.chat_id AND m.msg_id = t.msg_id
         WHERE t.chat_id = $1 AND t.thread_id = $2 AND m.deleted_at IS NULL",
    )
    .bind(chat_id)
    .bind(thread_id)
    .fetch_one(&mut *conn)
    .await?;
    let (Some(root_msg_id), Some(first_at), Some(last_at)) =
        (aggregate.root_msg_id, aggregate.first_at, aggregate.last_at)
    else {
        sqlx::query("DELETE FROM threads WHERE chat_id = $1 AND thread_id = $2")
            .bind(chat_id)
            .bind(thread_id)
            .execute(&mut *conn)
            .await?;
        return Ok(());
    };
    sqlx::query(
        "INSERT INTO threads (thread_id, chat_id, root_msg_id, msg_count, authors, replies, first_at, last_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now())
         ON CONFLICT (chat_id, thread_id) DO UPDATE SET
            root_msg_id = EXCLUDED.root_msg_id, msg_count = EXCLUDED.msg_count,
            authors = EXCLUDED.authors, replies = EXCLUDED.replies,
            first_at = EXCLUDED.first_at, last_at = EXCLUDED.last_at, updated_at = now()",
    )
    .bind(thread_id)
    .bind(chat_id)
    .bind(root_msg_id)
    .bind(i32::try_from(aggregate.msg_count).unwrap_or(i32::MAX))
    .bind(i32::try_from(aggregate.authors).unwrap_or(i32::MAX))
    .bind(i32::try_from(aggregate.replies).unwrap_or(i32::MAX))
    .bind(first_at)
    .bind(last_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
