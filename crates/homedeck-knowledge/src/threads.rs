//! Discussions (guide §9.6): which messages of a chat belong to one conversation.
//!
//! Three things join messages, and nothing is guessed from meaning:
//!
//! 1. a reply joins the message it answers;
//! 2. all messages of one forum topic are one discussion;
//! 3. a message with neither a reply nor a topic joins the message before it in the chat when
//!    the same sender wrote that one at most [`THREAD_GAP_SECONDS`] earlier.
//!
//! The `thread_id` of a message is the `msg_id` of the earliest message of its discussion.
//! Service messages stand alone. Deleted messages keep their place, so a deletion never
//! changes a discussion.
//!
//! New messages that come after every message the chat already has are attached one by one
//! ([`attach`]); anything else, such as older history arriving late, a reconciled chat or a
//! trimmed one, recomputes the whole chat ([`recompute`]). Both give the same answer.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, Transaction};

pub const THREAD_GAP_SECONDS: i64 = 3 * 60;

struct Row {
    msg_id: i64,
    reply_to: Option<i64>,
    topic_id: Option<i64>,
    sender_id: Option<i64>,
    date: i64,
    service: bool,
    thread_id: Option<i64>,
}

fn same_conversation(previous: &Row, next: &Row) -> bool {
    previous.sender_id.is_some()
        && previous.sender_id == next.sender_id
        && (next.date - previous.date).abs() <= THREAD_GAP_SECONDS
}

fn find(parent: &mut [usize], mut at: usize) -> usize {
    while parent[at] != at {
        parent[at] = parent[parent[at]];
        at = parent[at];
    }
    at
}

/// The smaller index, which is the earlier message, stays the root.
fn join(parent: &mut [usize], a: usize, b: usize) {
    let (a, b) = (find(parent, a), find(parent, b));
    parent[a.max(b)] = a.min(b);
}

/// Rebuilds the `thread_id` of every message of a chat.
pub(crate) fn recompute(tx: &Transaction<'_>, chat_id: i64) -> rusqlite::Result<()> {
    let rows: Vec<Row> = tx
        .prepare_cached(
            "SELECT msg_id, reply_to, topic_id, sender_id, date, service IS NOT NULL, thread_id \
             FROM messages WHERE chat_id = ?1 ORDER BY msg_id",
        )?
        .query_map([chat_id], |row| {
            Ok(Row {
                msg_id: row.get(0)?,
                reply_to: row.get(1)?,
                topic_id: row.get(2)?,
                sender_id: row.get(3)?,
                date: row.get(4)?,
                service: row.get(5)?,
                thread_id: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let position: HashMap<i64, usize> = rows
        .iter()
        .enumerate()
        .map(|(at, row)| (row.msg_id, at))
        .collect();
    let mut parent: Vec<usize> = (0..rows.len()).collect();
    let mut first_of_topic: HashMap<i64, usize> = HashMap::new();
    let mut previous: Option<usize> = None;
    for (at, row) in rows.iter().enumerate() {
        if row.service {
            continue;
        }
        if let Some(target) = row.reply_to.and_then(|id| position.get(&id)) {
            join(&mut parent, at, *target);
        }
        if let Some(topic) = row.topic_id {
            match first_of_topic.get(&topic) {
                Some(first) => join(&mut parent, at, *first),
                None => {
                    first_of_topic.insert(topic, at);
                }
            }
        }
        if row.reply_to.is_none()
            && row.topic_id.is_none()
            && let Some(before) = previous
            && same_conversation(&rows[before], row)
        {
            join(&mut parent, at, before);
        }
        previous = Some(at);
    }
    let mut update =
        tx.prepare_cached("UPDATE messages SET thread_id = ?3 WHERE chat_id = ?1 AND msg_id = ?2")?;
    for (at, row) in rows.iter().enumerate() {
        let root = rows[find(&mut parent, at)].msg_id;
        if row.thread_id != Some(root) {
            update.execute([chat_id, row.msg_id, root])?;
        }
    }
    Ok(())
}

/// Attaches messages that are all newer than everything else in the chat, oldest first.
pub(crate) fn attach(tx: &Transaction<'_>, chat_id: i64, new_ids: &[i64]) -> rusqlite::Result<()> {
    let mut ids = new_ids.to_vec();
    ids.sort_unstable();
    for msg_id in ids {
        attach_one(tx, chat_id, msg_id)?;
    }
    Ok(())
}

fn thread_of(tx: &Transaction<'_>, chat_id: i64, msg_id: i64) -> rusqlite::Result<Option<i64>> {
    tx.prepare_cached(
        "SELECT COALESCE(thread_id, msg_id) FROM messages WHERE chat_id = ?1 AND msg_id = ?2",
    )?
    .query_row([chat_id, msg_id], |row| row.get(0))
    .optional()
}

fn attach_one(tx: &Transaction<'_>, chat_id: i64, msg_id: i64) -> rusqlite::Result<()> {
    let (current, service) = tx
        .prepare_cached(
            "SELECT reply_to, topic_id, sender_id, date, service IS NOT NULL FROM messages \
             WHERE chat_id = ?1 AND msg_id = ?2",
        )?
        .query_row([chat_id, msg_id], |row| {
            Ok((
                Row {
                    msg_id,
                    reply_to: row.get(0)?,
                    topic_id: row.get(1)?,
                    sender_id: row.get(2)?,
                    date: row.get(3)?,
                    service: false,
                    thread_id: None,
                },
                row.get::<_, bool>(4)?,
            ))
        })?;
    let mut roots = vec![msg_id];
    if !service {
        if let Some(root) = current
            .reply_to
            .map(|target| thread_of(tx, chat_id, target))
            .transpose()?
            .flatten()
        {
            roots.push(root);
        }
        if let Some(topic) = current.topic_id {
            let root: Option<i64> = tx
                .prepare_cached(
                    "SELECT COALESCE(thread_id, msg_id) FROM messages \
                     WHERE chat_id = ?1 AND topic_id = ?2 AND msg_id < ?3 \
                     ORDER BY msg_id LIMIT 1",
                )?
                .query_row([chat_id, topic, msg_id], |row| row.get(0))
                .optional()?;
            roots.extend(root);
        }
        if current.reply_to.is_none() && current.topic_id.is_none() {
            let before = tx
                .prepare_cached(
                    "SELECT sender_id, date, COALESCE(thread_id, msg_id) FROM messages \
                     WHERE chat_id = ?1 AND msg_id < ?2 AND service IS NULL \
                     ORDER BY msg_id DESC LIMIT 1",
                )?
                .query_row([chat_id, msg_id], |row| {
                    Ok((
                        Row {
                            msg_id: 0,
                            reply_to: None,
                            topic_id: None,
                            sender_id: row.get(0)?,
                            date: row.get(1)?,
                            service: false,
                            thread_id: None,
                        },
                        row.get::<_, i64>(2)?,
                    ))
                })
                .optional()?;
            if let Some((before, root)) = before
                && same_conversation(&before, &current)
            {
                roots.push(root);
            }
        }
    }
    let root = roots.iter().copied().min().unwrap_or(msg_id);
    roots.sort_unstable();
    roots.dedup();
    for old in roots.into_iter().filter(|old| *old != root) {
        tx.prepare_cached(
            "UPDATE messages SET thread_id = ?3 WHERE chat_id = ?1 AND thread_id = ?2",
        )?
        .execute([chat_id, old, root])?;
    }
    tx.prepare_cached("UPDATE messages SET thread_id = ?3 WHERE chat_id = ?1 AND msg_id = ?2")?
        .execute([chat_id, msg_id, root])?;
    Ok(())
}
