//! Records to JSONL bytes: the key order of each kind is the field order of its struct.

use serde::{Serialize, Serializer};

use super::{DeleteRecord, MediaInfo, MediaSavedRecord, MessageRecord, Record, SCHEMA_VERSION};
use crate::time::UtcSeconds;

fn date<S: Serializer>(value: &UtcSeconds, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

fn optional_date<S: Serializer>(
    value: &Option<UtcSeconds>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(moment) => serializer.collect_str(moment),
        None => serializer.serialize_none(),
    }
}

#[derive(Serialize)]
struct MediaLine<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    mime: &'a Option<String>,
    size: Option<i64>,
    duration: Option<i64>,
    width: Option<i64>,
    height: Option<i64>,
    file_name: &'a Option<String>,
    file: &'a Option<String>,
}

impl<'a> MediaLine<'a> {
    fn new(media: &'a MediaInfo) -> Self {
        Self {
            kind: &media.kind,
            mime: &media.mime,
            size: media.size,
            duration: media.duration,
            width: media.width,
            height: media.height,
            file_name: &media.file_name,
            file: &media.file,
        }
    }
}

#[derive(Serialize)]
struct MessageLine<'a> {
    v: u32,
    kind: &'static str,
    source: &'static str,
    chat_id: i64,
    msg_id: i64,
    #[serde(serialize_with = "date")]
    date: UtcSeconds,
    #[serde(serialize_with = "optional_date")]
    edit_date: Option<UtcSeconds>,
    #[serde(serialize_with = "date")]
    fetched_at: UtcSeconds,
    sender_id: Option<i64>,
    sender_name: &'a Option<String>,
    sender_username: &'a Option<String>,
    text: &'a str,
    reply_to_msg_id: Option<i64>,
    topic_id: Option<i64>,
    grouped_id: Option<i64>,
    forwarded: bool,
    service: &'a Option<String>,
    link: &'a Option<String>,
    media: Option<MediaLine<'a>>,
}

#[derive(Serialize)]
struct EditLine<'a> {
    v: u32,
    kind: &'static str,
    chat_id: i64,
    msg_id: i64,
    #[serde(serialize_with = "date")]
    edit_date: UtcSeconds,
    text: &'a str,
    media: Option<MediaLine<'a>>,
    detected_by: &'a str,
    #[serde(serialize_with = "date")]
    fetched_at: UtcSeconds,
}

#[derive(Serialize)]
struct DeleteLine<'a> {
    v: u32,
    kind: &'static str,
    chat_id: i64,
    msg_ids: &'a [i64],
    detected_by: &'a str,
    #[serde(serialize_with = "date")]
    fetched_at: UtcSeconds,
}

#[derive(Serialize)]
struct MediaSavedLine<'a> {
    v: u32,
    kind: &'static str,
    chat_id: i64,
    msg_id: i64,
    file: &'a str,
    #[serde(serialize_with = "date")]
    fetched_at: UtcSeconds,
}

/// JSON text with U+2028, U+2029 and U+0085 written as escapes: they are line breaks to
/// `str.splitlines` and to JavaScript, and a line must stay one line for every reader.
pub fn escape_line_breaks(text: &str) -> String {
    if !text.contains(['\u{2028}', '\u{2029}', '\u{85}']) {
        return text.to_string();
    }
    text.replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
        .replace('\u{85}', "\\u0085")
}

fn compact<T: Serialize>(line: &T) -> String {
    // Cannot fail: the structs hold strings, integers and booleans under string keys.
    serde_json::to_string(line).expect("plain record structs always serialise")
}

pub fn json_line_bytes(record: &Record) -> Vec<u8> {
    let json = match record {
        Record::Message(message) => compact(&message_line(message)),
        Record::Edit(edit) => compact(&EditLine {
            v: SCHEMA_VERSION,
            kind: "edit",
            chat_id: edit.chat_id,
            msg_id: edit.msg_id,
            edit_date: edit.edit_date,
            text: &edit.text,
            media: edit.media.as_ref().map(MediaLine::new),
            detected_by: &edit.detected_by,
            fetched_at: edit.fetched_at,
        }),
        Record::Delete(delete) => compact(&delete_line(delete)),
        Record::MediaSaved(saved) => compact(&media_saved_line(saved)),
    };
    let mut bytes = escape_line_breaks(&json).into_bytes();
    bytes.push(b'\n');
    bytes
}

fn message_line(message: &MessageRecord) -> MessageLine<'_> {
    MessageLine {
        v: SCHEMA_VERSION,
        kind: "message",
        source: "telegram",
        chat_id: message.chat_id,
        msg_id: message.msg_id,
        date: message.date,
        edit_date: message.edit_date,
        fetched_at: message.fetched_at,
        sender_id: message.sender_id,
        sender_name: &message.sender_name,
        sender_username: &message.sender_username,
        text: &message.text,
        reply_to_msg_id: message.reply_to_msg_id,
        topic_id: message.topic_id,
        grouped_id: message.grouped_id,
        forwarded: message.forwarded,
        service: &message.service,
        link: &message.link,
        media: message.media.as_ref().map(MediaLine::new),
    }
}

fn delete_line(delete: &DeleteRecord) -> DeleteLine<'_> {
    DeleteLine {
        v: SCHEMA_VERSION,
        kind: "delete",
        chat_id: delete.chat_id,
        msg_ids: &delete.msg_ids,
        detected_by: &delete.detected_by,
        fetched_at: delete.fetched_at,
    }
}

fn media_saved_line(saved: &MediaSavedRecord) -> MediaSavedLine<'_> {
    MediaSavedLine {
        v: SCHEMA_VERSION,
        kind: "media_saved",
        chat_id: saved.chat_id,
        msg_id: saved.msg_id,
        file: &saved.file,
        fetched_at: saved.fetched_at,
    }
}
