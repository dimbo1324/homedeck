//! `messages`: upserts of new records, edits, deletions.

use std::collections::HashMap;

use jiff::Timestamp;
use server_db::to_db;
use sqlx::{PgConnection, Postgres, QueryBuilder};

use crate::error::Result;
use crate::rows::{DeleteRow, EditRow, MessageRow};

/// 23 columns: 500 rows stay far below Postgres's 65 535 bind parameters.
const ROWS_PER_STATEMENT: usize = 500;

/// The part that owns a row is the newest one that wrote it: an older part read later (a
/// sealed part that was offline, a retried chat) does not take the overlap months back.
/// `hd_part_number` is in migration 0009; a row with no part counts as 0.
///
/// A re-read of a message record must not take back an edit applied later: the edit's own
/// record may sit in a part that is not read again.
const KEEP_EDIT: &str = "(messages.edit_date IS NOT NULL \
     AND (EXCLUDED.edit_date IS NULL OR EXCLUDED.edit_date < messages.edit_date))";

fn conflict_clause() -> String {
    format!(
        " ON CONFLICT (chat_id, msg_id, date) DO UPDATE SET
            edit_date = CASE WHEN {KEEP_EDIT} THEN messages.edit_date ELSE EXCLUDED.edit_date END,
            text = CASE WHEN {KEEP_EDIT} THEN messages.text ELSE EXCLUDED.text END,
            lang = CASE WHEN {KEEP_EDIT} THEN messages.lang ELSE EXCLUDED.lang END,
            text_hash = CASE WHEN {KEEP_EDIT} THEN messages.text_hash ELSE EXCLUDED.text_hash END,
            simhash = CASE WHEN {KEEP_EDIT} THEN messages.simhash ELSE EXCLUDED.simhash END,
            tsv = CASE WHEN {KEEP_EDIT} THEN messages.tsv
                       ELSE hd_message_tsv(EXCLUDED.lang, EXCLUDED.text, messages.aux_text) END,
            sender_id = COALESCE(EXCLUDED.sender_id, messages.sender_id),
            reply_to = EXCLUDED.reply_to,
            topic_id = EXCLUDED.topic_id,
            grouped_id = EXCLUDED.grouped_id,
            forwarded = EXCLUDED.forwarded,
            service = EXCLUDED.service,
            link = COALESCE(EXCLUDED.link, messages.link),
            media = COALESCE(EXCLUDED.media, messages.media),
            views = COALESCE(EXCLUDED.views, messages.views),
            forwards = COALESCE(EXCLUDED.forwards, messages.forwards),
            reactions = COALESCE(EXCLUDED.reactions, messages.reactions),
            reactions_total = COALESCE(EXCLUDED.reactions_total, messages.reactions_total),
            urls = COALESCE(EXCLUDED.urls, messages.urls),
            archive_part = EXCLUDED.archive_part,
            updated_at = now()
         WHERE hd_part_number(messages.archive_part) <= hd_part_number(EXCLUDED.archive_part)"
    )
}

/// One row per `(chat, message, date)`: a multi-row upsert may not touch a row twice. The
/// last record wins, as it does when the lines are applied one by one.
pub(crate) fn dedupe(rows: Vec<MessageRow>) -> Vec<MessageRow> {
    let mut position: HashMap<(i64, i64, Timestamp), usize> = HashMap::with_capacity(rows.len());
    let mut kept: Vec<MessageRow> = Vec::with_capacity(rows.len());
    for row in rows {
        let key = (row.chat_id, row.msg_id, row.date);
        match position.get(&key) {
            Some(index) => kept[*index] = row,
            None => {
                position.insert(key, kept.len());
                kept.push(row);
            }
        }
    }
    kept
}

pub(crate) async fn upsert(conn: &mut PgConnection, rows: &[MessageRow]) -> Result<()> {
    let conflict = conflict_clause();
    for chunk in rows.chunks(ROWS_PER_STATEMENT) {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO messages (chat_id, msg_id, date, edit_date, sender_id, text, reply_to, \
             topic_id, grouped_id, forwarded, service, link, media, views, forwards, reactions, \
             reactions_total, urls, lang, text_hash, simhash, tsv, archive_part) ",
        );
        builder.push_values(chunk, |mut tuple, row| {
            tuple
                .push_bind(row.chat_id)
                .push_bind(row.msg_id)
                .push_bind(to_db(row.date))
                .push_bind(row.edit_date.map(to_db))
                .push_bind(row.sender_id)
                .push_bind(&row.text)
                .push_bind(row.reply_to)
                .push_bind(row.topic_id)
                .push_bind(row.grouped_id)
                .push_bind(row.forwarded)
                .push_bind(&row.service)
                .push_bind(&row.link)
                .push_bind(&row.media)
                .push_bind(row.views)
                .push_bind(row.forwards)
                .push_bind(&row.reactions)
                .push_bind(row.reactions_total)
                .push_bind(&row.hidden_urls)
                .push_bind(&row.analysis.lang)
                .push_bind(row.analysis.text_hash)
                .push_bind(row.analysis.simhash);
            tuple.push("hd_message_tsv(");
            tuple.push_bind_unseparated(&row.analysis.lang);
            tuple.push_unseparated(", ");
            tuple.push_bind_unseparated(&row.text);
            tuple.push_unseparated(", NULL)");
            tuple.push_bind(&row.archive_part);
        });
        builder.push(&conflict);
        builder.build().execute(&mut *conn).await?;
    }
    Ok(())
}

/// A message an edit reached, with the date that is part of its key.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EditHit {
    pub(crate) chat_id: i64,
    pub(crate) msg_id: i64,
    pub(crate) date: Timestamp,
}

/// The newest edit per message only: the older ones would be overwritten anyway.
fn latest_edits(edits: &[EditRow]) -> Vec<&EditRow> {
    let mut latest: HashMap<(i64, i64), &EditRow> = HashMap::with_capacity(edits.len());
    for edit in edits {
        let slot = latest.entry((edit.chat_id, edit.msg_id)).or_insert(edit);
        if edit.edit_date >= slot.edit_date {
            *slot = edit;
        }
    }
    latest.into_values().collect()
}

/// Applies edits to rows that exist and are not newer than the edit. Rows the statement
/// returns are reported even when the edit was already applied (a replay), so that the
/// event of an edit whose publish failed is published again.
pub(crate) async fn apply_edits(
    conn: &mut PgConnection,
    edits: &[EditRow],
) -> Result<Vec<EditHit>> {
    let latest = latest_edits(edits);
    if latest.is_empty() {
        return Ok(Vec::new());
    }
    let chat_ids: Vec<i64> = latest.iter().map(|edit| edit.chat_id).collect();
    let msg_ids: Vec<i64> = latest.iter().map(|edit| edit.msg_id).collect();
    let epochs: Vec<i64> = latest
        .iter()
        .map(|edit| edit.edit_date.as_second())
        .collect();
    let bodies: Vec<Option<String>> = latest.iter().map(|edit| edit.text.clone()).collect();
    let langs: Vec<Option<String>> = latest
        .iter()
        .map(|edit| edit.analysis.lang.clone())
        .collect();
    let hashes: Vec<Option<i64>> = latest.iter().map(|edit| edit.analysis.text_hash).collect();
    let simhashes: Vec<Option<i64>> = latest.iter().map(|edit| edit.analysis.simhash).collect();
    let rows: Vec<(i64, i64, jiff_sqlx::Timestamp)> = sqlx::query_as(
        "UPDATE messages m SET
            text = v.body, edit_date = to_timestamp(v.edit_epoch), lang = v.lang,
            text_hash = v.text_hash, simhash = v.simhash,
            tsv = hd_message_tsv(v.lang, v.body, m.aux_text), updated_at = now()
         FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::text[],
                     $6::bigint[], $7::bigint[])
              AS v(chat_id, msg_id, edit_epoch, body, lang, text_hash, simhash)
         WHERE m.chat_id = v.chat_id AND m.msg_id = v.msg_id
           AND (m.edit_date IS NULL OR m.edit_date <= to_timestamp(v.edit_epoch))
         RETURNING m.chat_id, m.msg_id, m.date",
    )
    .bind(chat_ids)
    .bind(msg_ids)
    .bind(epochs)
    .bind(bodies)
    .bind(langs)
    .bind(hashes)
    .bind(simhashes)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(chat_id, msg_id, date)| EditHit {
            chat_id,
            msg_id,
            date: date.to_jiff(),
        })
        .collect())
}

/// Marks the messages of one deletion record deleted (keeping an earlier mark) and returns
/// the ids that exist; a deletion may arrive without the messages' dates, so rows are found
/// by `(chat_id, msg_id)`.
pub(crate) async fn apply_delete(
    conn: &mut PgConnection,
    deletion: &DeleteRow,
) -> Result<Vec<i64>> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "UPDATE messages SET deleted_at = COALESCE(deleted_at, to_timestamp($3)), updated_at = now()
         WHERE chat_id = $1 AND msg_id = ANY($2)
         RETURNING msg_id",
    )
    .bind(deletion.chat_id)
    .bind(deletion.msg_ids.clone())
    .bind(deletion.deleted_at.as_second())
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().map(|(msg_id,)| msg_id).collect())
}

#[cfg(test)]
mod tests;
