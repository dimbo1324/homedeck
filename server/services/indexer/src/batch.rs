//! Applying one prepared batch: rows first, in one transaction; the events it implies are
//! returned for the caller to publish after the commit (spec §5.4: write, publish, only then
//! advance the progress mark).

use std::collections::{HashMap, HashSet};

use server_common::events::{MediaJob, MediaType};
use server_db::partitions::PartitionCache;
use sqlx::PgPool;

use crate::error::Result;
use crate::events::{self, PendingEvent};
use crate::rows::{Batch, EditRow, LinkRef};
use crate::store::links::MessageLink;
use crate::store::media::SavedUpsert;
use crate::store::{aux_text, links, media, messages};

fn latest_edit_per_message(edits: &[EditRow]) -> HashMap<(i64, i64), &EditRow> {
    let mut latest: HashMap<(i64, i64), &EditRow> = HashMap::new();
    for edit in edits {
        let slot = latest.entry((edit.chat_id, edit.msg_id)).or_insert(edit);
        if edit.edit_date >= slot.edit_date {
            *slot = edit;
        }
    }
    latest
}

struct LinkOccurrence<'a> {
    chat_id: i64,
    msg_id: i64,
    date: jiff::Timestamp,
    link: &'a LinkRef,
}

/// Writes the batch and returns the events to publish. Replays are safe: every statement is
/// an upsert, and an event is derived from what the database holds, not from what changed.
pub(crate) async fn apply(
    pool: &PgPool,
    partitions: &PartitionCache,
    source: &str,
    chat_id: i64,
    batch: Batch,
) -> Result<Vec<PendingEvent>> {
    let Batch {
        messages: raw_messages,
        edits,
        deletes,
        media_meta,
        saved,
        ..
    } = batch;
    let rows = messages::dedupe(raw_messages);
    let mut months = HashSet::new();
    for row in &rows {
        if months.insert(row.date.strftime("%Y-%m").to_string()) {
            partitions.ensure(pool, row.date).await?;
        }
    }

    let mut out: Vec<PendingEvent> = Vec::new();
    let mut occurrences: Vec<LinkOccurrence<'_>> = Vec::new();
    let mut aux_pairs: HashSet<(i64, i64)> = HashSet::new();
    let mut tx = pool.begin().await?;

    if !rows.is_empty() {
        messages::upsert(&mut tx, &rows).await?;
    }
    if !media_meta.is_empty() {
        media::upsert_meta(&mut tx, &media_meta).await?;
    }
    for row in &rows {
        out.push(events::ingested(source, row));
        if !row.links.is_empty() || row.media_kind.is_some() {
            aux_pairs.insert((row.chat_id, row.msg_id));
        }
        occurrences.extend(row.links.iter().map(|link| LinkOccurrence {
            chat_id: row.chat_id,
            msg_id: row.msg_id,
            date: row.date,
            link,
        }));
    }

    let latest = latest_edit_per_message(&edits);
    let hits = messages::apply_edits(&mut tx, &edits).await?;
    for hit in hits {
        let Some(edit) = latest.get(&(hit.chat_id, hit.msg_id)) else {
            continue;
        };
        out.push(events::edited(source, hit.date, edit));
        if !edit.links.is_empty() {
            aux_pairs.insert((hit.chat_id, hit.msg_id));
        }
        occurrences.extend(edit.links.iter().map(|link| LinkOccurrence {
            chat_id: hit.chat_id,
            msg_id: hit.msg_id,
            date: hit.date,
            link,
        }));
    }

    for deletion in &deletes {
        let found = messages::apply_delete(&mut tx, deletion).await?;
        if !found.is_empty() {
            out.push(events::deleted(
                source,
                deletion.chat_id,
                found,
                deletion.deleted_at,
            ));
        }
    }

    if !saved.is_empty() {
        out.extend(apply_saved(&mut tx, source, chat_id, &saved, &mut aux_pairs).await?);
    }

    let fresh = links::fresh_hashes(
        &mut tx,
        occurrences
            .iter()
            .map(|occurrence| occurrence.link.hash.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect(),
    )
    .await?;
    let link_rows_all: Vec<MessageLink> = occurrences
        .iter()
        .map(|occurrence| MessageLink {
            chat_id: occurrence.chat_id,
            msg_id: occurrence.msg_id,
            date: occurrence.date,
            url_hash: occurrence.link.hash.clone(),
            internal: occurrence.link.internal,
        })
        .collect();
    links::upsert_message_links(&mut tx, link_rows_all).await?;
    for occurrence in &occurrences {
        if occurrence.link.internal.is_none() && !fresh.contains(&occurrence.link.hash) {
            out.push(events::link_found(
                source,
                &occurrence.link.url,
                &occurrence.link.hash,
                occurrence.chat_id,
                occurrence.msg_id,
                occurrence.date,
            ));
        }
    }

    let pairs: Vec<(i64, i64)> = aux_pairs.into_iter().collect();
    aux_text::rebuild(&mut tx, &pairs).await?;
    tx.commit().await?;
    Ok(out)
}

async fn apply_saved(
    conn: &mut sqlx::PgConnection,
    source: &str,
    chat_id: i64,
    saved: &[crate::rows::SavedMedia],
    aux_pairs: &mut HashSet<(i64, i64)>,
) -> Result<Vec<PendingEvent>> {
    let keys: Vec<(i64, i64)> = saved
        .iter()
        .map(|file| (file.chat_id, file.msg_id))
        .collect();
    let context = media::message_context(conn, &keys).await?;
    let mut upserts = Vec::new();
    for file in saved {
        let Some(message) = context.get(&(file.chat_id, file.msg_id)) else {
            continue;
        };
        let Some(kind) = message.kind.clone() else {
            continue;
        };
        let processed = MediaType::parse(&kind).job_subject().is_some();
        upserts.push(SavedUpsert {
            chat_id: file.chat_id,
            msg_id: file.msg_id,
            date: message.date,
            kind,
            mime: message.mime.clone(),
            file_path: file.file_path.clone(),
            sha256: file.sha256.clone(),
            size: file.size,
            duration: message.duration,
            status: if processed { "pending" } else { "skipped" },
        });
    }
    if upserts.is_empty() {
        return Ok(Vec::new());
    }
    let statuses = media::upsert_saved(conn, &upserts).await?;
    let lang_hint: Option<String> =
        sqlx::query_scalar("SELECT lang_hint FROM chats WHERE chat_id = $1")
            .bind(chat_id)
            .fetch_optional(&mut *conn)
            .await?
            .flatten();
    let mut out = Vec::new();
    for upsert in &upserts {
        aux_pairs.insert((upsert.chat_id, upsert.msg_id));
        let pending = statuses
            .get(&(upsert.chat_id, upsert.msg_id))
            .is_some_and(|status| status == "pending");
        if !pending {
            continue;
        }
        let job = MediaJob {
            chat_id: upsert.chat_id,
            msg_id: upsert.msg_id,
            date: upsert.date,
            media_type: MediaType::parse(&upsert.kind),
            file_path: upsert.file_path.clone(),
            sha256: upsert.sha256.clone(),
            mime: upsert.mime.clone(),
            size: u64::try_from(upsert.size).ok(),
            duration_s: upsert.duration,
            grouped_id: context
                .get(&(upsert.chat_id, upsert.msg_id))
                .and_then(|message| message.grouped_id),
            lang_hint: lang_hint.clone(),
            candidate: false,
        };
        out.extend(events::media(source, &job));
    }
    Ok(out)
}
