"""The event envelope and every payload, mirroring `server-common/src/events.rs` field for
field. A change starts in `contracts/events/` and lands here and in Rust in one commit."""

from datetime import UTC, datetime
from enum import StrEnum
from functools import lru_cache
from typing import Annotated, Any, Generic, Literal, Self, TypeVar, cast

from pydantic import AwareDatetime, BaseModel, ConfigDict, Field, JsonValue, TypeAdapter
from ulid import ULID

from homedeck_common import subjects

ENVELOPE_VERSION = 1
MAX_EVENT_TEXT_BYTES = 4096

Timestamp = AwareDatetime
NonNegative = Annotated[int, Field(ge=0)]
T = TypeVar("T")


def utc_now() -> datetime:
    return datetime.now(UTC)


class Model(BaseModel):
    """Base of every contract model: unknown fields are ignored (as serde does), `None`
    fields are optional, and aliases (`from`, `type`) are used on output."""

    model_config = ConfigDict(extra="ignore", populate_by_name=True, serialize_by_alias=True)

    def to_json_dict(self) -> dict[str, Any]:
        return self.model_dump(mode="json", by_alias=True)

    def to_json_bytes(self) -> bytes:
        return self.model_dump_json(by_alias=True).encode("utf-8")


def new_event_id() -> str:
    return str(ULID())


def message_event_id(kind: str, chat_id: int, msg_id: int, version: int) -> str:
    return f"{kind}:{chat_id}:{msg_id}:{version}"


def blob_event_id(kind: str, sha256: str) -> str:
    return f"{kind}:{sha256}"


class Envelope(Model, Generic[T]):
    v: int = ENVELOPE_VERSION
    id: str
    kind: str = Field(alias="type")
    ts: Timestamp
    source: str
    payload: T

    @classmethod
    def new(cls, kind: str, source: str, payload: T) -> Self:
        return cls(id=new_event_id(), type=kind, ts=utc_now(), source=source, payload=payload)

    @classmethod
    def with_id(cls, event_id: str, kind: str, source: str, payload: T) -> Self:
        """An envelope whose id is derived from the event's own key, so that re-emitting the
        same fact is dropped by JetStream's duplicate window and by idempotent consumers."""
        return cls(id=event_id, type=kind, ts=utc_now(), source=source, payload=payload)

    def encode(self) -> bytes:
        return self.model_dump_json(by_alias=True).encode("utf-8")


class _RawEnvelope(Model):
    v: int
    id: str
    kind: str = Field(alias="type")
    ts: Timestamp
    source: str
    payload: JsonValue


@lru_cache(maxsize=64)
def _adapter(payload_type: Any) -> TypeAdapter[Any]:
    return TypeAdapter(payload_type)


def decode_envelope(data: bytes, payload_type: type[T] | TypeAdapter[T]) -> Envelope[T]:
    """Validates the envelope, then its payload as `payload_type`. Raises
    `pydantic.ValidationError` on a malformed event."""
    head = _RawEnvelope.model_validate_json(data)
    adapter = (
        payload_type
        if isinstance(payload_type, TypeAdapter)
        else cast("TypeAdapter[T]", _adapter(payload_type))
    )
    payload = adapter.validate_python(head.payload)
    return Envelope(
        v=head.v, id=head.id, type=head.kind, ts=head.ts, source=head.source, payload=payload
    )


def clip_text(text: str) -> tuple[str, bool]:
    """Cuts a text to at most `MAX_EVENT_TEXT_BYTES` of UTF-8 on a character boundary."""
    data = text.encode("utf-8")
    if len(data) <= MAX_EVENT_TEXT_BYTES:
        return text, False
    return data[:MAX_EVENT_TEXT_BYTES].decode("utf-8", errors="ignore"), True


# --- Messages ---


class MediaType(StrEnum):
    VOICE = "voice"
    VIDEO_NOTE = "video_note"
    AUDIO = "audio"
    PHOTO = "photo"
    DOCUMENT = "document"
    VIDEO = "video"
    STICKER = "sticker"
    OTHER = "other"

    @classmethod
    def parse(cls, value: str) -> Self:
        try:
            return cls(value)
        except ValueError:
            return cls("other")

    def job_subject(self) -> str | None:
        """The subject a job for this type goes to, or `None` for a type nobody processes."""
        return _MEDIA_SUBJECTS.get(self)


_MEDIA_SUBJECTS: dict[MediaType, str] = {
    MediaType.VOICE: subjects.MEDIA_VOICE,
    MediaType.VIDEO_NOTE: subjects.MEDIA_VIDEO_NOTE,
    MediaType.AUDIO: subjects.MEDIA_AUDIO,
    MediaType.PHOTO: subjects.MEDIA_PHOTO,
    MediaType.DOCUMENT: subjects.MEDIA_DOCUMENT,
}


class MsgIngested(Model):
    chat_id: int
    msg_id: int
    date: Timestamp
    text: str | None = None
    text_truncated: bool = False
    lang: str | None = None
    text_hash: int | None = None
    sender_id: int | None = None
    reply_to: int | None = None
    topic_id: int | None = None
    grouped_id: int | None = None
    forwarded: bool = False
    service: str | None = None
    media_type: MediaType | None = None
    url_count: NonNegative = 0


class MsgEdited(Model):
    chat_id: int
    msg_id: int
    date: Timestamp
    edit_date: Timestamp
    text: str | None = None
    text_truncated: bool = False
    lang: str | None = None
    text_hash: int | None = None


class MsgDeleted(Model):
    chat_id: int
    msg_ids: list[int]
    deleted_at: Timestamp


# --- Media ---


class MediaJob(Model):
    chat_id: int
    msg_id: int
    date: Timestamp
    media_type: MediaType
    file_path: str
    sha256: str
    mime: str | None = None
    size: NonNegative | None = None
    duration_s: float | None = None
    grouped_id: int | None = None
    lang_hint: str | None = None
    candidate: bool = False


class MediaRef(Model):
    chat_id: int
    msg_id: int
    date: Timestamp
    sha256: str
    media_type: MediaType


# --- Links ---


class LinkFound(Model):
    url: str
    url_hash: str
    chat_id: int
    msg_id: int
    date: Timestamp


class LinkResult(Model):
    url_hash: str
    url: str
    final_url: str | None = None
    domain: str
    status: str
    content_type: str | None = None
    title: str | None = None
    text: str | None = None
    lang: str | None = None
    fetched_at: Timestamp
    extractor: str | None = None
    error: str | None = None


# --- Enrichment results ---


class EmbeddingTarget(StrEnum):
    TEXT = "text"
    MEDIA = "media"
    LINK = "link"


class InternalLink(Model):
    chat_id: int
    msg_id: int


class TranscriptDone(Model):
    kind: Literal["transcript"] = "transcript"
    media: MediaRef
    model: str
    lang: str | None = None
    chars: NonNegative


class OcrDone(Model):
    kind: Literal["ocr"] = "ocr"
    media: MediaRef
    model: str
    chars: NonNegative


class VisionDone(Model):
    kind: Literal["vision"] = "vision"
    media: MediaRef
    model: str
    chars: NonNegative


class DocumentDone(Model):
    kind: Literal["document"] = "document"
    media: MediaRef
    model: str
    pages: NonNegative
    chars: NonNegative


class LinkDone(Model):
    kind: Literal["link"] = "link"
    link: LinkResult
    internal: InternalLink | None = None


class EmbeddingDone(Model):
    kind: Literal["embedding"] = "embedding"
    chat_id: int
    msg_id: int
    target: EmbeddingTarget
    model: str


class RelevanceDone(Model):
    kind: Literal["relevance"] = "relevance"
    chat_id: int
    msg_id: int
    date: Timestamp
    topic: str
    score: float
    decided_by: str


class FailedDone(Model):
    kind: Literal["failed"] = "failed"
    stage: str
    media: MediaRef | None = None
    url_hash: str | None = None
    error: str


EnrichDone = Annotated[
    TranscriptDone
    | OcrDone
    | VisionDone
    | DocumentDone
    | LinkDone
    | EmbeddingDone
    | RelevanceDone
    | FailedDone,
    Field(discriminator="kind"),
]
ENRICH_DONE_ADAPTER = TypeAdapter(EnrichDone)

_ENRICH_SUBJECTS: dict[str, str] = {
    "transcript": subjects.ENRICH_TRANSCRIPT,
    "ocr": subjects.ENRICH_OCR,
    "vision": subjects.ENRICH_VISION,
    "document": subjects.ENRICH_DOCUMENT,
    "link": subjects.ENRICH_LINK,
    "embedding": subjects.ENRICH_EMBEDDING,
    "relevance": subjects.ENRICH_RELEVANCE,
    "failed": subjects.ENRICH_FAILED,
}


def enrich_subject(done: BaseModel) -> str:
    """The subject an `EnrichDone` variant is published on."""
    kind = getattr(done, "kind", None)
    if not isinstance(kind, str) or kind not in _ENRICH_SUBJECTS:
        raise ValueError("not an EnrichDone variant")
    return _ENRICH_SUBJECTS[kind]


# --- Digests ---


class DigestStatus(StrEnum):
    BUILDING = "building"
    DRAFT = "draft"
    APPROVED = "approved"
    PUBLISHED = "published"
    REJECTED = "rejected"
    FAILED = "failed"


class DigestEvent(Model):
    digest_id: int
    status: DigestStatus
    target: str
    period_from: Timestamp
    period_to: Timestamp
    publish_at: Timestamp | None = None


# --- Alerts ---


class AlertLevel(StrEnum):
    INFO = "info"
    WARNING = "warning"
    CRITICAL = "critical"


class Alert(Model):
    level: AlertLevel
    code: str
    service: str
    message: str
    details: JsonValue = None


# --- Jobs ---


class DigestBuildJob(Model):
    period_from: Timestamp
    period_to: Timestamp
    target: str
    chat_tags: list[str] = Field(default_factory=list[str])
    chat_ids: list[int] = Field(default_factory=list[int])
    style: str | None = None
    requested_by: str
    schedule: str | None = None


class DigestRewriteJob(Model):
    digest_id: int
    item_no: NonNegative | None = None
    instructions: str | None = None
    requested_by: str


class ReindexJob(Model):
    chat_id: int | None = None
    from_: Timestamp | None = Field(default=None, alias="from")
    requested_by: str = ""


class PeriodJob(Model):
    from_: Timestamp | None = Field(default=None, alias="from")
    to: Timestamp | None = None
    requested_by: str = ""


# --- Heartbeat and embedding (core NATS) ---


class Heartbeat(Model):
    service: str
    at: Timestamp
    version: str


class EmbedKind(StrEnum):
    QUERY = "query"
    PASSAGE = "passage"


class EmbedRequest(Model):
    texts: list[str]
    kind: EmbedKind = EmbedKind.QUERY


class EmbedReply(Model):
    model: str
    dim: NonNegative
    vectors: list[list[float]]
    error: str | None = None
