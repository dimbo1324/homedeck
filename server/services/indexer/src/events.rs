//! The events a batch emits, with deterministic ids (`server_common::ids`): a re-read part
//! or a reindex emits the same facts again, and JetStream's duplicate window and the
//! consumers' own idempotency drop the repeat.

use futures::StreamExt;
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use server_common::bus::Bus;
use server_common::error::CommonError;
use server_common::events::{
    Envelope, LinkFound, MediaJob, MediaType, MsgDeleted, MsgEdited, MsgIngested, clip_text,
};
use server_common::{ids, subjects};

use crate::rows::{EditRow, MessageRow};

pub(crate) struct PendingEvent {
    subject: String,
    envelope: Envelope<Value>,
}

fn pending<T: Serialize>(
    subject: String,
    id: String,
    kind: &str,
    source: &str,
    payload: &T,
) -> PendingEvent {
    // The payloads are plain structs of numbers and strings: they always serialise.
    let payload = serde_json::to_value(payload).unwrap_or(Value::Null);
    PendingEvent {
        subject,
        envelope: Envelope::with_id(id, kind, source, payload),
    }
}

fn text_of(text: Option<&str>) -> (Option<String>, bool) {
    match text {
        Some(text) => {
            let (clipped, truncated) = clip_text(text);
            (Some(clipped), truncated)
        }
        None => (None, false),
    }
}

pub(crate) fn ingested(source: &str, row: &MessageRow) -> PendingEvent {
    let (text, text_truncated) = text_of(row.text.as_deref());
    let payload = MsgIngested {
        chat_id: row.chat_id,
        msg_id: row.msg_id,
        date: row.date,
        text,
        text_truncated,
        lang: row.analysis.lang.clone(),
        text_hash: row.analysis.text_hash,
        sender_id: row.sender_id,
        reply_to: row.reply_to,
        topic_id: row.topic_id,
        grouped_id: row.grouped_id,
        forwarded: row.forwarded,
        service: row.service.clone(),
        media_type: row.media_kind.as_deref().map(MediaType::parse),
        url_count: u32::try_from(row.links.len()).unwrap_or(u32::MAX),
    };
    pending(
        subjects::msg_ingested(row.chat_id),
        ids::message_event_id("msg.ingested", row.chat_id, row.msg_id, 0),
        "msg.ingested",
        source,
        &payload,
    )
}

pub(crate) fn edited(source: &str, date: Timestamp, edit: &EditRow) -> PendingEvent {
    let (text, text_truncated) = text_of(edit.text.as_deref());
    let payload = MsgEdited {
        chat_id: edit.chat_id,
        msg_id: edit.msg_id,
        date,
        edit_date: edit.edit_date,
        text,
        text_truncated,
        lang: edit.analysis.lang.clone(),
        text_hash: edit.analysis.text_hash,
    };
    pending(
        subjects::msg_edited(edit.chat_id),
        ids::message_event_id(
            "msg.edited",
            edit.chat_id,
            edit.msg_id,
            edit.edit_date.as_second(),
        ),
        "msg.edited",
        source,
        &payload,
    )
}

pub(crate) fn deleted(
    source: &str,
    chat_id: i64,
    msg_ids: Vec<i64>,
    deleted_at: Timestamp,
) -> PendingEvent {
    let anchor = msg_ids.iter().copied().min().unwrap_or(0);
    let payload = MsgDeleted {
        chat_id,
        msg_ids,
        deleted_at,
    };
    pending(
        subjects::msg_deleted(chat_id),
        ids::message_event_id("msg.deleted", chat_id, anchor, deleted_at.as_second()),
        "msg.deleted",
        source,
        &payload,
    )
}

/// `None` for a type nobody processes (video, stickers, anything else).
pub(crate) fn media(source: &str, job: &MediaJob) -> Option<PendingEvent> {
    let subject = job.media_type.job_subject()?;
    let digest: String = job.sha256.chars().take(16).collect();
    let kind = format!("media.{}.{digest}", job.media_type.as_str());
    Some(pending(
        subject.to_string(),
        ids::message_event_id(&kind, job.chat_id, job.msg_id, 0),
        subject,
        source,
        job,
    ))
}

pub(crate) fn link_found(
    source: &str,
    url: &str,
    url_hash: &str,
    chat_id: i64,
    msg_id: i64,
    date: Timestamp,
) -> PendingEvent {
    let payload = LinkFound {
        url: url.to_string(),
        url_hash: url_hash.to_string(),
        chat_id,
        msg_id,
        date,
    };
    pending(
        subjects::LINK_FOUND.to_string(),
        ids::message_event_id(&format!("link.found.{url_hash}"), chat_id, msg_id, 0),
        subjects::LINK_FOUND,
        source,
        &payload,
    )
}

/// Publishes with a window of acknowledgements in flight; the first failure ends it. Events
/// that did go out are repeated with the same ids next time, so a partial publish is safe.
pub(crate) async fn publish_all(
    bus: &Bus,
    events: Vec<PendingEvent>,
    concurrency: usize,
) -> Result<(), CommonError> {
    let mut stream = futures::stream::iter(events)
        .map(|event| async move { bus.publish(&event.subject, &event.envelope).await })
        .buffer_unordered(concurrency.max(1));
    while let Some(outcome) = stream.next().await {
        outcome?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
