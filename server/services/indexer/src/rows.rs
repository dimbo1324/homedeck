//! What a batch of archive lines turns into before it touches the database.

use jiff::Timestamp;
use serde_json::Value;

/// A link found in a message, normalised and hashed; `internal` is the archive message a
/// `t.me` link points to, when it is one of ours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkRef {
    pub(crate) url: String,
    pub(crate) hash: String,
    pub(crate) internal: Option<(i64, i64)>,
}

/// What text analysis (level 0, spec §6.3) says about a message's text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Analysis {
    pub(crate) lang: Option<String>,
    pub(crate) text_hash: Option<i64>,
    pub(crate) simhash: Option<i64>,
}

#[derive(Debug, Clone)]
pub(crate) struct MessageRow {
    pub(crate) chat_id: i64,
    pub(crate) msg_id: i64,
    pub(crate) date: Timestamp,
    pub(crate) edit_date: Option<Timestamp>,
    pub(crate) sender_id: Option<i64>,
    pub(crate) text: Option<String>,
    pub(crate) reply_to: Option<i64>,
    pub(crate) topic_id: Option<i64>,
    pub(crate) grouped_id: Option<i64>,
    pub(crate) forwarded: bool,
    pub(crate) service: Option<String>,
    pub(crate) link: Option<String>,
    pub(crate) media: Option<Value>,
    pub(crate) views: Option<i32>,
    pub(crate) forwards: Option<i32>,
    pub(crate) reactions: Option<Value>,
    pub(crate) reactions_total: Option<i32>,
    pub(crate) hidden_urls: Option<Vec<String>>,
    pub(crate) analysis: Analysis,
    pub(crate) archive_part: String,
    pub(crate) links: Vec<LinkRef>,
    pub(crate) media_kind: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct EditRow {
    pub(crate) chat_id: i64,
    pub(crate) msg_id: i64,
    pub(crate) edit_date: Timestamp,
    pub(crate) text: Option<String>,
    pub(crate) analysis: Analysis,
    pub(crate) links: Vec<LinkRef>,
}

#[derive(Debug, Clone)]
pub(crate) struct DeleteRow {
    pub(crate) chat_id: i64,
    pub(crate) msg_ids: Vec<i64>,
    pub(crate) deleted_at: Timestamp,
}

/// The media a message announces (from its record); the file arrives later with `media_saved`.
#[derive(Debug, Clone)]
pub(crate) struct MediaMeta {
    pub(crate) chat_id: i64,
    pub(crate) msg_id: i64,
    pub(crate) date: Timestamp,
    pub(crate) kind: String,
    pub(crate) mime: Option<String>,
    pub(crate) size: Option<i64>,
    pub(crate) duration: Option<f64>,
}

/// A file the collector saved, hashed while the batch was prepared.
#[derive(Debug, Clone)]
pub(crate) struct SavedMedia {
    pub(crate) chat_id: i64,
    pub(crate) msg_id: i64,
    pub(crate) file_path: String,
    pub(crate) sha256: String,
    pub(crate) size: i64,
}

/// The lines of one batch, interpreted. `records` counts the lines that were records.
#[derive(Debug, Default)]
pub(crate) struct Batch {
    pub(crate) messages: Vec<MessageRow>,
    pub(crate) edits: Vec<EditRow>,
    pub(crate) deletes: Vec<DeleteRow>,
    pub(crate) media_meta: Vec<MediaMeta>,
    pub(crate) saved: Vec<SavedMedia>,
    pub(crate) records: u64,
    pub(crate) unreadable_lines: u64,
    pub(crate) missing_files: u64,
}
