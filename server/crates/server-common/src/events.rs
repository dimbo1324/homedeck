//! The event envelope and every payload, as `server/contracts/events/*.schema.json`
//! describes them. The schemas are the source of truth: a change starts there, and an
//! incompatible one takes a new envelope version `v` (spec §9.2.1).
//!
//! Payloads stay small (spec §5.4): keys, at most 4 KB of text, a path and a hash.
//! Anything larger is read from Postgres or the archive. The one exception is a link's
//! extracted text, since the linker has no database to leave it in.

use jiff::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::ids;

pub const ENVELOPE_VERSION: u32 = 1;
/// The longest message text carried in an event, in bytes; the rest is in Postgres.
pub const MAX_EVENT_TEXT_BYTES: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope<T> {
    pub v: u32,
    /// A ULID; the idempotency key of the event, also sent as `Nats-Msg-Id`.
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub ts: Timestamp,
    pub source: String,
    pub payload: T,
}

impl<T: Serialize> Envelope<T> {
    pub fn new(kind: impl Into<String>, source: impl Into<String>, payload: T) -> Self {
        Self {
            v: ENVELOPE_VERSION,
            id: ids::new_event_id(),
            kind: kind.into(),
            ts: Timestamp::now(),
            source: source.into(),
            payload,
        }
    }

    /// An envelope whose id is derived from the event's own key, so that re-emitting the same
    /// fact (a reindex, a replayed part) is dropped by JetStream's duplicate window and
    /// recognised by idempotent consumers.
    pub fn with_id(
        id: impl Into<String>,
        kind: impl Into<String>,
        source: impl Into<String>,
        payload: T,
    ) -> Self {
        Self {
            v: ENVELOPE_VERSION,
            id: id.into(),
            kind: kind.into(),
            ts: Timestamp::now(),
            source: source.into(),
            payload,
        }
    }

    pub fn encode(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }
}

impl<T: DeserializeOwned> Envelope<T> {
    pub fn decode(bytes: &[u8]) -> serde_json::Result<Self> {
        serde_json::from_slice(bytes)
    }
}

/// Cuts a text to at most [`MAX_EVENT_TEXT_BYTES`] on a character boundary.
pub fn clip_text(text: &str) -> (String, bool) {
    if text.len() <= MAX_EVENT_TEXT_BYTES {
        return (text.to_string(), false);
    }
    let mut end = MAX_EVENT_TEXT_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true)
}

// --- Messages ---

/// `msg.ingested.<chat_id>`: a message reached Postgres for the first time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsgIngested {
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: Timestamp,
    pub text: Option<String>,
    #[serde(default)]
    pub text_truncated: bool,
    pub lang: Option<String>,
    pub text_hash: Option<i64>,
    pub sender_id: Option<i64>,
    pub reply_to: Option<i64>,
    pub topic_id: Option<i64>,
    pub grouped_id: Option<i64>,
    #[serde(default)]
    pub forwarded: bool,
    pub service: Option<String>,
    pub media_type: Option<MediaType>,
    #[serde(default)]
    pub url_count: u32,
}

/// `msg.edited.<chat_id>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsgEdited {
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: Timestamp,
    pub edit_date: Timestamp,
    pub text: Option<String>,
    #[serde(default)]
    pub text_truncated: bool,
    pub lang: Option<String>,
    pub text_hash: Option<i64>,
}

/// `msg.deleted.<chat_id>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MsgDeleted {
    pub chat_id: i64,
    pub msg_ids: Vec<i64>,
    pub deleted_at: Timestamp,
}

// --- Media ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaType {
    Voice,
    VideoNote,
    Audio,
    Photo,
    Document,
    Video,
    Sticker,
    Other,
}

impl MediaType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Voice => "voice",
            Self::VideoNote => "video_note",
            Self::Audio => "audio",
            Self::Photo => "photo",
            Self::Document => "document",
            Self::Video => "video",
            Self::Sticker => "sticker",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "voice" => Self::Voice,
            "video_note" => Self::VideoNote,
            "audio" => Self::Audio,
            "photo" => Self::Photo,
            "document" => Self::Document,
            "video" => Self::Video,
            "sticker" => Self::Sticker,
            _ => Self::Other,
        }
    }

    /// The subject a job for this type goes to, or `None` for a type nobody processes
    /// (video, stickers, GIFs: spec §6.5 F-VI-5).
    pub fn job_subject(self) -> Option<&'static str> {
        use crate::subjects::*;
        match self {
            Self::Voice => Some(MEDIA_VOICE),
            Self::VideoNote => Some(MEDIA_VIDEO_NOTE),
            Self::Audio => Some(MEDIA_AUDIO),
            Self::Photo => Some(MEDIA_PHOTO),
            Self::Document => Some(MEDIA_DOCUMENT),
            Self::Video | Self::Sticker | Self::Other => None,
        }
    }
}

/// `media.<type>`: a downloaded file waiting to be understood.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaJob {
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: Timestamp,
    pub media_type: MediaType,
    /// Relative to the archive root, with `/` separators; `p<n>/` in front for a file in storage
    /// part 2 or later. Resolved only through `server_common::storage::Storage::resolve_media`.
    pub file_path: String,
    pub sha256: String,
    pub mime: Option<String>,
    pub size: Option<u64>,
    pub duration_s: Option<f64>,
    pub grouped_id: Option<i64>,
    /// The chat's language hint, so the transcriber can pick its model without a lookup.
    pub lang_hint: Option<String>,
    /// Whether the message is a candidate for an answer or a digest (VLM rule, level 3).
    #[serde(default)]
    pub candidate: bool,
}

/// The message a piece of media belongs to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaRef {
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: Timestamp,
    pub sha256: String,
    pub media_type: MediaType,
}

// --- Links ---

/// `link.found`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkFound {
    /// Normalised: no `utm_*`, `fbclid`, fragment.
    pub url: String,
    pub url_hash: String,
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkResult {
    pub url_hash: String,
    pub url: String,
    pub final_url: Option<String>,
    pub domain: String,
    /// `ok`, `skipped`, `blocked` (SSRF), `too_large`, `unsupported`, `http_<code>`, `error`.
    pub status: String,
    pub content_type: Option<String>,
    pub title: Option<String>,
    pub text: Option<String>,
    pub lang: Option<String>,
    pub fetched_at: Timestamp,
    /// How the text was obtained: `trafilatura`, `playwright`, `yt-dlp`, `pypdf`.
    pub extractor: Option<String>,
    pub error: Option<String>,
}

// --- Enrichment results ---

/// `enrich.done.<kind>`; the subject's last token is the variant's tag.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EnrichDone {
    /// Already written to `message_media.text` and `media_blobs` by the transcriber.
    Transcript {
        media: MediaRef,
        model: String,
        lang: Option<String>,
        chars: usize,
    },
    /// Already written by vision.
    Ocr {
        media: MediaRef,
        model: String,
        chars: usize,
    },
    Vision {
        media: MediaRef,
        model: String,
        chars: usize,
    },
    Document {
        media: MediaRef,
        model: String,
        pages: u32,
        chars: usize,
    },
    /// Not yet written anywhere: the indexer stores it in `links` (the linker has no database).
    Link {
        link: LinkResult,
        /// When the URL was a `t.me` link to a message of the archive: that message.
        internal: Option<InternalLink>,
    },
    Embedding {
        chat_id: i64,
        msg_id: i64,
        target: EmbeddingTarget,
        model: String,
    },
    Relevance {
        chat_id: i64,
        msg_id: i64,
        date: Timestamp,
        topic: String,
        score: f32,
        decided_by: String,
    },
    /// A stage gave up on an item for good (as opposed to a retry).
    Failed {
        stage: String,
        media: Option<MediaRef>,
        url_hash: Option<String>,
        error: String,
    },
}

impl EnrichDone {
    pub fn subject(&self) -> &'static str {
        use crate::subjects::*;
        match self {
            Self::Transcript { .. } => ENRICH_TRANSCRIPT,
            Self::Ocr { .. } => ENRICH_OCR,
            Self::Vision { .. } => ENRICH_VISION,
            Self::Document { .. } => ENRICH_DOCUMENT,
            Self::Link { .. } => ENRICH_LINK,
            Self::Embedding { .. } => ENRICH_EMBEDDING,
            Self::Relevance { .. } => ENRICH_RELEVANCE,
            Self::Failed { .. } => ENRICH_FAILED,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddingTarget {
    Text,
    Media,
    Link,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalLink {
    pub chat_id: i64,
    pub msg_id: i64,
}

// --- Digests ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DigestStatus {
    Building,
    Draft,
    Approved,
    Published,
    Rejected,
    Failed,
}

impl DigestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Building => "building",
            Self::Draft => "draft",
            Self::Approved => "approved",
            Self::Published => "published",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
        }
    }
}

/// `digest.draft | approved | published | rejected`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestEvent {
    pub digest_id: i64,
    pub status: DigestStatus,
    pub target: String,
    pub period_from: Timestamp,
    pub period_to: Timestamp,
    /// For `approved` in auto mode: when it will be published unless rejected.
    pub publish_at: Option<Timestamp>,
}

// --- Alerts ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertLevel {
    Info,
    Warning,
    Critical,
}

impl AlertLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
}

/// `evt.alert.<level>`. `message` is written for the owner and holds no message text, name,
/// phone number, invitation hash or token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Alert {
    pub level: AlertLevel,
    /// A stable machine code: `wake`, `flood_wait`, `disk_high`, `disk_freed`, `service_down`,
    /// `service_up`, `job_failed`, `no_access`, `login`, `digest_failed`, `backup_failed`,
    /// `backup_check_ok`, `backup_check_failed`, `quality_drop`, `disk_low`, `report_morning`,
    /// `report_weekly`, `spending_warn`, `spending_limit`, `models_exhausted`,
    /// `models_recovered`.
    pub code: String,
    pub service: String,
    pub message: String,
    #[serde(default)]
    pub details: serde_json::Value,
}

// --- Jobs ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestBuildJob {
    pub period_from: Timestamp,
    pub period_to: Timestamp,
    pub target: String,
    pub chat_tags: Vec<String>,
    pub chat_ids: Vec<i64>,
    pub style: Option<String>,
    /// Who asked: `scheduler`, `tg:<id>`, `cli`, `mcp`.
    pub requested_by: String,
    pub schedule: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestRewriteJob {
    pub digest_id: i64,
    /// `None` rewrites the whole digest; `Some(n)` one item (1-based).
    pub item_no: Option<u32>,
    pub instructions: Option<String>,
    pub requested_by: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReindexJob {
    pub chat_id: Option<i64>,
    pub from: Option<Timestamp>,
    pub requested_by: String,
}

/// `job.rollups`, `job.hot`, `job.topics`, `job.reconcile`, `job.golden`: work over a
/// period, defaulting to "since the last run" when `from` is empty.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PeriodJob {
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    pub requested_by: String,
}

// --- Heartbeat and embedding (core NATS) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heartbeat {
    pub service: String,
    pub at: Timestamp,
    pub version: String,
}

/// `rpc.embed` request. `kind` picks the instruction prefix where a model has one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbedRequest {
    pub texts: Vec<String>,
    #[serde(default)]
    pub kind: EmbedKind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedKind {
    #[default]
    Query,
    Passage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbedReply {
    pub model: String,
    pub dim: usize,
    pub vectors: Vec<Vec<f32>>,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests;
