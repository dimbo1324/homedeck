//! The bus's names: streams, subjects and durable consumers (spec §5.4). A subject named
//! anywhere else in the code is a bug; the contracts in `server/contracts/events/` describe
//! the payload of each.

use std::time::Duration;

const DAY: Duration = Duration::from_secs(24 * 3600);

/// A JetStream stream and what it keeps.
#[derive(Debug, Clone, Copy)]
pub struct StreamSpec {
    pub name: &'static str,
    pub subjects: &'static [&'static str],
    pub max_age: Duration,
}

pub const STREAM_MSG: StreamSpec = StreamSpec {
    name: "MSG",
    subjects: &["msg.>"],
    max_age: Duration::from_secs(14 * 24 * 3600),
};
pub const STREAM_MEDIA: StreamSpec = StreamSpec {
    name: "MEDIA",
    subjects: &["media.>"],
    max_age: Duration::from_secs(30 * 24 * 3600),
};
pub const STREAM_LINK: StreamSpec = StreamSpec {
    name: "LINK",
    subjects: &["link.>"],
    max_age: Duration::from_secs(30 * 24 * 3600),
};
pub const STREAM_ENRICH: StreamSpec = StreamSpec {
    name: "ENRICH",
    subjects: &["enrich.>"],
    max_age: Duration::from_secs(7 * 24 * 3600),
};
pub const STREAM_DIGEST: StreamSpec = StreamSpec {
    name: "DIGEST",
    subjects: &["digest.>"],
    max_age: Duration::from_secs(90 * 24 * 3600),
};
pub const STREAM_ALERT: StreamSpec = StreamSpec {
    name: "ALERT",
    subjects: &["evt.alert.>"],
    max_age: Duration::from_secs(7 * 24 * 3600),
};
/// Work the scheduler or a person asked for: a digest, a reindex, a rollup. Kept a week so
/// a job published while its worker was down still runs when the worker comes back.
pub const STREAM_JOBS: StreamSpec = StreamSpec {
    name: "JOBS",
    subjects: &["job.>"],
    max_age: Duration::from_secs(7 * 24 * 3600),
};

pub const ALL_STREAMS: [StreamSpec; 7] = [
    STREAM_MSG,
    STREAM_MEDIA,
    STREAM_LINK,
    STREAM_ENRICH,
    STREAM_DIGEST,
    STREAM_ALERT,
    STREAM_JOBS,
];

/// The window inside which JetStream drops a second publish with the same event id.
pub const DUPLICATE_WINDOW: Duration = Duration::from_secs(120);

/// The KV bucket of short-lived locks; an entry not renewed within this age is gone.
pub const LOCKS_BUCKET: &str = "locks";
pub const LOCK_TTL: Duration = Duration::from_secs(10 * 60);
pub const GPU_LOCK_KEY: &str = "gpu";

/// Delivery policy of every durable consumer (spec §5.4): five attempts with growing
/// pauses; after the fifth the job goes to `failed_jobs` and an alert is raised.
pub const MAX_DELIVER: i64 = 5;
pub const BACKOFF: [Duration; 4] = [
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(30 * 60),
];
/// How long a handler may hold a message before JetStream offers it again. A handler that
/// runs longer (a long transcription) calls `in_progress` to extend it.
pub const ACK_WAIT: Duration = Duration::from_secs(5 * 60);

pub const fn retention_days(spec: &StreamSpec) -> u64 {
    spec.max_age.as_secs() / DAY.as_secs()
}

// --- Messages (stream MSG) ---

pub fn msg_ingested(chat_id: i64) -> String {
    format!("msg.ingested.{chat_id}")
}
pub fn msg_edited(chat_id: i64) -> String {
    format!("msg.edited.{chat_id}")
}
pub fn msg_deleted(chat_id: i64) -> String {
    format!("msg.deleted.{chat_id}")
}
pub const MSG_INGESTED_ALL: &str = "msg.ingested.>";
pub const MSG_EDITED_ALL: &str = "msg.edited.>";
pub const MSG_DELETED_ALL: &str = "msg.deleted.>";

// --- Media (stream MEDIA) ---

pub const MEDIA_VOICE: &str = "media.voice";
pub const MEDIA_VIDEO_NOTE: &str = "media.video_note";
pub const MEDIA_AUDIO: &str = "media.audio";
pub const MEDIA_PHOTO: &str = "media.photo";
pub const MEDIA_DOCUMENT: &str = "media.document";

// --- Links (stream LINK) ---

pub const LINK_FOUND: &str = "link.found";

// --- Enrichment results (stream ENRICH) ---

pub fn enrich_done(kind: &str) -> String {
    format!("enrich.done.{kind}")
}
pub const ENRICH_TRANSCRIPT: &str = "enrich.done.transcript";
pub const ENRICH_OCR: &str = "enrich.done.ocr";
pub const ENRICH_VISION: &str = "enrich.done.vision";
pub const ENRICH_DOCUMENT: &str = "enrich.done.document";
pub const ENRICH_LINK: &str = "enrich.done.link";
pub const ENRICH_EMBEDDING: &str = "enrich.done.embedding";
pub const ENRICH_RELEVANCE: &str = "enrich.done.relevance";
pub const ENRICH_FAILED: &str = "enrich.done.failed";

// --- Digests (stream DIGEST) ---

pub const DIGEST_DRAFT: &str = "digest.draft";
pub const DIGEST_APPROVED: &str = "digest.approved";
pub const DIGEST_PUBLISHED: &str = "digest.published";
pub const DIGEST_REJECTED: &str = "digest.rejected";

// --- Alerts (stream ALERT) ---

pub fn alert(level: &str) -> String {
    format!("evt.alert.{level}")
}

// --- Jobs (stream JOBS) ---

pub const JOB_DIGEST_BUILD: &str = "job.digest.build";
pub const JOB_DIGEST_REWRITE: &str = "job.digest.rewrite";
pub const JOB_REINDEX: &str = "job.reindex";
pub const JOB_RECONCILE: &str = "job.reconcile";
pub const JOB_ROLLUPS: &str = "job.rollups";
pub const JOB_HOT: &str = "job.hot";
pub const JOB_TOPICS: &str = "job.topics";
pub const JOB_GOLDEN: &str = "job.golden";

// --- Core NATS, no stream ---

/// Request-reply to the collector: `ctl.collector.<command>` (see [`crate::ctl`]).
pub fn ctl_collector(command: &str) -> String {
    format!("ctl.collector.{command}")
}
/// The collector's status, every 10 s and on every change.
pub const COLLECTOR_STATUS: &str = "evt.collector.status";
/// A service that cannot write to Postgres (the linker) reports its heartbeat here; the
/// control API records it.
pub fn heartbeat(service: &str) -> String {
    format!("evt.heartbeat.{service}")
}
pub const HEARTBEAT_ALL: &str = "evt.heartbeat.*";
/// Request-reply to the enricher: embed texts with the server's embedding model.
pub const RPC_EMBED: &str = "rpc.embed";

/// Durable consumer names, one per (service, purpose).
pub mod consumers {
    pub const ENRICHER_MSG: &str = "enricher-msg";
    pub const ENRICHER_ENRICH: &str = "enricher-enrich";
    pub const ENRICHER_JOBS: &str = "enricher-jobs";
    pub const ANALYTICS_MSG: &str = "analytics-msg";
    pub const ANALYTICS_ENRICH: &str = "analytics-enrich";
    pub const ANALYTICS_JOBS: &str = "analytics-jobs";
    pub const INDEXER_ENRICH: &str = "indexer-enrich";
    pub const INDEXER_JOBS: &str = "indexer-jobs";
    pub const TRANSCRIBER: &str = "transcriber";
    pub const VISION: &str = "vision";
    pub const LINKER: &str = "linker";
    pub const AGENT_JOBS: &str = "agent-jobs";
    pub const BOT_DIGEST: &str = "bot-digest";
    pub const BOT_ALERT: &str = "bot-alert";
}

#[cfg(test)]
mod tests;
