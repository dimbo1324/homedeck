"""The bus's names: streams, subjects and durable consumers (`subjects.rs`). A subject named
anywhere else in the code is a bug. Durations are seconds (nats-py takes seconds)."""

from dataclasses import dataclass
from typing import Final

DAY: Final = 24 * 3600.0


@dataclass(frozen=True, slots=True)
class StreamSpec:
    name: str
    subjects: tuple[str, ...]
    max_age: float


STREAM_MSG: Final = StreamSpec("MSG", ("msg.>",), 14 * DAY)
STREAM_MEDIA: Final = StreamSpec("MEDIA", ("media.>",), 30 * DAY)
STREAM_LINK: Final = StreamSpec("LINK", ("link.>",), 30 * DAY)
STREAM_ENRICH: Final = StreamSpec("ENRICH", ("enrich.>",), 7 * DAY)
STREAM_DIGEST: Final = StreamSpec("DIGEST", ("digest.>",), 90 * DAY)
STREAM_ALERT: Final = StreamSpec("ALERT", ("evt.alert.>",), 7 * DAY)
STREAM_JOBS: Final = StreamSpec("JOBS", ("job.>",), 7 * DAY)

ALL_STREAMS: Final = (
    STREAM_MSG,
    STREAM_MEDIA,
    STREAM_LINK,
    STREAM_ENRICH,
    STREAM_DIGEST,
    STREAM_ALERT,
    STREAM_JOBS,
)

DUPLICATE_WINDOW: Final = 120.0

LOCKS_BUCKET: Final = "locks"
LOCK_TTL: Final = 10 * 60.0
GPU_LOCK_KEY: Final = "gpu"

MAX_DELIVER: Final = 5
BACKOFF: Final = (10.0, 60.0, 5 * 60.0, 30 * 60.0)
ACK_WAIT: Final = 5 * 60.0


def retention_days(spec: StreamSpec) -> int:
    return int(spec.max_age // DAY)


# --- Messages (stream MSG) ---


def msg_ingested(chat_id: int) -> str:
    return f"msg.ingested.{chat_id}"


def msg_edited(chat_id: int) -> str:
    return f"msg.edited.{chat_id}"


def msg_deleted(chat_id: int) -> str:
    return f"msg.deleted.{chat_id}"


MSG_INGESTED_ALL: Final = "msg.ingested.>"
MSG_EDITED_ALL: Final = "msg.edited.>"
MSG_DELETED_ALL: Final = "msg.deleted.>"

# --- Media (stream MEDIA) ---

MEDIA_VOICE: Final = "media.voice"
MEDIA_VIDEO_NOTE: Final = "media.video_note"
MEDIA_AUDIO: Final = "media.audio"
MEDIA_PHOTO: Final = "media.photo"
MEDIA_DOCUMENT: Final = "media.document"

# --- Links (stream LINK) ---

LINK_FOUND: Final = "link.found"

# --- Enrichment results (stream ENRICH) ---


def enrich_done(kind: str) -> str:
    return f"enrich.done.{kind}"


ENRICH_TRANSCRIPT: Final = "enrich.done.transcript"
ENRICH_OCR: Final = "enrich.done.ocr"
ENRICH_VISION: Final = "enrich.done.vision"
ENRICH_DOCUMENT: Final = "enrich.done.document"
ENRICH_LINK: Final = "enrich.done.link"
ENRICH_EMBEDDING: Final = "enrich.done.embedding"
ENRICH_RELEVANCE: Final = "enrich.done.relevance"
ENRICH_FAILED: Final = "enrich.done.failed"

# --- Digests (stream DIGEST) ---

DIGEST_DRAFT: Final = "digest.draft"
DIGEST_APPROVED: Final = "digest.approved"
DIGEST_PUBLISHED: Final = "digest.published"
DIGEST_REJECTED: Final = "digest.rejected"

# --- Alerts (stream ALERT) ---


def alert(level: str) -> str:
    return f"evt.alert.{level}"


# --- Jobs (stream JOBS) ---

JOB_DIGEST_BUILD: Final = "job.digest.build"
JOB_DIGEST_REWRITE: Final = "job.digest.rewrite"
JOB_REINDEX: Final = "job.reindex"
JOB_RECONCILE: Final = "job.reconcile"
JOB_ROLLUPS: Final = "job.rollups"
JOB_HOT: Final = "job.hot"
JOB_TOPICS: Final = "job.topics"
JOB_GOLDEN: Final = "job.golden"

# --- Core NATS, no stream ---


def ctl_collector(command: str) -> str:
    return f"ctl.collector.{command}"


COLLECTOR_STATUS: Final = "evt.collector.status"


def heartbeat(service: str) -> str:
    return f"evt.heartbeat.{service}"


HEARTBEAT_ALL: Final = "evt.heartbeat.*"
RPC_EMBED: Final = "rpc.embed"


class Consumers:
    """Durable consumer names, one per (service, purpose)."""

    ENRICHER_MSG: Final = "enricher-msg"
    ENRICHER_ENRICH: Final = "enricher-enrich"
    ENRICHER_JOBS: Final = "enricher-jobs"
    ANALYTICS_MSG: Final = "analytics-msg"
    ANALYTICS_ENRICH: Final = "analytics-enrich"
    ANALYTICS_JOBS: Final = "analytics-jobs"
    INDEXER_ENRICH: Final = "indexer-enrich"
    INDEXER_JOBS: Final = "indexer-jobs"
    TRANSCRIBER: Final = "transcriber"
    VISION: Final = "vision"
    LINKER: Final = "linker"
    AGENT_JOBS: Final = "agent-jobs"
    BOT_DIGEST: Final = "bot-digest"
    BOT_ALERT: Final = "bot-alert"
