//! JSONL bytes to records, as tolerant as ChatImport's `from_dict`: missing optional fields
//! are `None`, optional fields of the wrong type are `None`, and a line that is not a record
//! is `None` rather than an error. Nothing here panics on any input.

use serde_json::{Map, Value};

use super::{
    DETECTED_EVENT, DeleteRecord, EditRecord, MediaInfo, MediaSavedRecord, MessageRecord, Record,
};
use crate::time::UtcSeconds;

type Object = Map<String, Value>;

pub fn decode_line(raw: &[u8]) -> Option<Record> {
    let text = std::str::from_utf8(raw).ok()?;
    let value: Value = serde_json::from_str(text).ok()?;
    record_from_value(&value)
}

pub fn record_from_value(value: &Value) -> Option<Record> {
    let data = value.as_object()?;
    match data.get("kind")?.as_str()? {
        "message" => message(data).map(Record::Message),
        "edit" => edit(data).map(Record::Edit),
        "delete" => delete(data).map(Record::Delete),
        "media_saved" => media_saved(data).map(Record::MediaSaved),
        _ => None,
    }
}

/// Below `i64::MAX` (about 9.22e18) with room to spare, so that truncating cannot saturate.
const I64_SAFE_FLOAT: f64 = 9.0e18;

/// Python's `int(value)` for the JSON values it accepts: integers, whole or fractional
/// numbers (truncated), booleans and numeric strings.
pub(crate) fn lenient_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            let float = number.as_f64()?;
            (float.is_finite() && float.abs() < I64_SAFE_FLOAT).then(|| float.trunc() as i64)
        }),
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Python's `str(value)` for strings and numbers; anything else has no sensible text.
pub(crate) fn lenient_str(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Python's truthiness of a decoded JSON value.
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_none_or(|float| float != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

pub(crate) fn lenient_date(value: &Value) -> Option<UtcSeconds> {
    UtcSeconds::parse(value.as_str()?)
}

fn required_int(data: &Object, key: &str) -> Option<i64> {
    lenient_int(data.get(key)?)
}

fn required_date(data: &Object, key: &str) -> Option<UtcSeconds> {
    lenient_date(data.get(key)?)
}

/// `Ok(None)` for an absent or falsy value, `Err` when it is set but is not a date.
fn optional_date(data: &Object, key: &str) -> Result<Option<UtcSeconds>, ()> {
    match data.get(key) {
        Some(value) if truthy(value) => lenient_date(value).map(Some).ok_or(()),
        _ => Ok(None),
    }
}

fn optional_media(data: &Object) -> Result<Option<MediaInfo>, ()> {
    match data.get("media") {
        Some(value) if truthy(value) => media_info(value).map(Some).ok_or(()),
        _ => Ok(None),
    }
}

fn optional_i64(data: &Object, key: &str) -> Option<i64> {
    data.get(key)?.as_i64()
}

fn optional_string(data: &Object, key: &str) -> Option<String> {
    data.get(key)?.as_str().map(str::to_string)
}

fn text(data: &Object) -> String {
    optional_string(data, "text").unwrap_or_default()
}

fn detected_by(data: &Object) -> String {
    optional_string(data, "detected_by").unwrap_or_else(|| DETECTED_EVENT.to_string())
}

fn media_info(value: &Value) -> Option<MediaInfo> {
    let data = value.as_object()?;
    Some(MediaInfo {
        kind: lenient_str(data.get("type")?)?,
        mime: optional_string(data, "mime"),
        size: optional_i64(data, "size"),
        duration: optional_i64(data, "duration"),
        width: optional_i64(data, "width"),
        height: optional_i64(data, "height"),
        file_name: optional_string(data, "file_name"),
        file: optional_string(data, "file"),
    })
}

fn message(data: &Object) -> Option<MessageRecord> {
    Some(MessageRecord {
        chat_id: required_int(data, "chat_id")?,
        msg_id: required_int(data, "msg_id")?,
        date: required_date(data, "date")?,
        fetched_at: required_date(data, "fetched_at")?,
        text: text(data),
        edit_date: optional_date(data, "edit_date").ok()?,
        sender_id: optional_i64(data, "sender_id"),
        sender_name: optional_string(data, "sender_name"),
        sender_username: optional_string(data, "sender_username"),
        reply_to_msg_id: optional_i64(data, "reply_to_msg_id"),
        topic_id: optional_i64(data, "topic_id"),
        grouped_id: optional_i64(data, "grouped_id"),
        forwarded: data.get("forwarded").is_some_and(truthy),
        service: optional_string(data, "service"),
        link: optional_string(data, "link"),
        media: optional_media(data).ok()?,
    })
}

fn edit(data: &Object) -> Option<EditRecord> {
    Some(EditRecord {
        chat_id: required_int(data, "chat_id")?,
        msg_id: required_int(data, "msg_id")?,
        edit_date: required_date(data, "edit_date")?,
        fetched_at: required_date(data, "fetched_at")?,
        text: text(data),
        media: optional_media(data).ok()?,
        detected_by: detected_by(data),
    })
}

fn delete(data: &Object) -> Option<DeleteRecord> {
    let msg_ids = data
        .get("msg_ids")?
        .as_array()?
        .iter()
        .map(lenient_int)
        .collect::<Option<Vec<_>>>()?;
    Some(DeleteRecord {
        chat_id: required_int(data, "chat_id")?,
        msg_ids,
        fetched_at: required_date(data, "fetched_at")?,
        detected_by: detected_by(data),
    })
}

fn media_saved(data: &Object) -> Option<MediaSavedRecord> {
    Some(MediaSavedRecord {
        chat_id: required_int(data, "chat_id")?,
        msg_id: required_int(data, "msg_id")?,
        file: lenient_str(data.get("file")?)?,
        fetched_at: required_date(data, "fetched_at")?,
    })
}
