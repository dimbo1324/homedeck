//! One line of an archive part. `write` and `read` hold the two directions.

use crate::time::UtcSeconds;

pub mod read;
pub mod write;

pub const SCHEMA_VERSION: u32 = 1;

/// How an edit or a deletion came to be known.
pub const DETECTED_EVENT: &str = "event";
pub const DETECTED_RECHECK: &str = "recheck";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Record {
    Message(MessageRecord),
    Edit(EditRecord),
    Delete(DeleteRecord),
    MediaSaved(MediaSavedRecord),
}

/// `service` and `MediaInfo::kind` stay strings: a newer writer may add a value, and an
/// archive must not become unreadable because of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRecord {
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: UtcSeconds,
    pub fetched_at: UtcSeconds,
    pub text: String,
    pub edit_date: Option<UtcSeconds>,
    pub sender_id: Option<i64>,
    pub sender_name: Option<String>,
    pub sender_username: Option<String>,
    pub reply_to_msg_id: Option<i64>,
    pub topic_id: Option<i64>,
    pub grouped_id: Option<i64>,
    pub forwarded: bool,
    pub service: Option<String>,
    pub link: Option<String>,
    pub media: Option<MediaInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditRecord {
    pub chat_id: i64,
    pub msg_id: i64,
    pub edit_date: UtcSeconds,
    pub fetched_at: UtcSeconds,
    pub text: String,
    pub media: Option<MediaInfo>,
    pub detected_by: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteRecord {
    pub chat_id: i64,
    pub msg_ids: Vec<i64>,
    pub fetched_at: UtcSeconds,
    pub detected_by: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaSavedRecord {
    pub chat_id: i64,
    pub msg_id: i64,
    /// Relative to the chat folder, with forward slashes.
    pub file: String,
    pub fetched_at: UtcSeconds,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaInfo {
    /// `type` on disk: `photo`, `sticker`, `voice`, `video_note`, `video`, `audio`, `document`.
    pub kind: String,
    pub mime: Option<String>,
    pub size: Option<i64>,
    pub duration: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub file_name: Option<String>,
    pub file: Option<String>,
}

impl Record {
    pub fn chat_id(&self) -> i64 {
        match self {
            Self::Message(record) => record.chat_id,
            Self::Edit(record) => record.chat_id,
            Self::Delete(record) => record.chat_id,
            Self::MediaSaved(record) => record.chat_id,
        }
    }

    /// The moment that decides which month's file a record belongs to.
    pub fn event_date(&self) -> UtcSeconds {
        match self {
            Self::Message(record) => record.date,
            Self::Edit(record) => record.edit_date,
            Self::Delete(record) => record.fetched_at,
            Self::MediaSaved(record) => record.fetched_at,
        }
    }

    /// The id that orders a record inside a part; a deletion sorts by its highest id.
    pub fn sort_id(&self) -> i64 {
        match self {
            Self::Message(record) => record.msg_id,
            Self::Edit(record) => record.msg_id,
            Self::Delete(record) => record.msg_ids.iter().copied().max().unwrap_or(0),
            Self::MediaSaved(record) => record.msg_id,
        }
    }
}
