"""The HTTP contracts of the control API and the agent (`api.rs`), field for field."""

from enum import StrEnum
from typing import Final

from pydantic import Field, JsonValue

from homedeck_common.ctl import CollectorStatus
from homedeck_common.events import DigestStatus, Model, NonNegative, Timestamp
from homedeck_common.settings import DigestMode

HEADER_ACTOR: Final = "x-actor"
HEADER_CHANNEL: Final = "x-channel"


class ApiErrorBody(Model):
    code: str
    message: str


class Confirm(Model):
    confirm: bool = False


class Accepted(Model):
    accepted: bool
    detail: str | None = None
    job_id: str | None = None


# --- status ---


class ServiceHealth(Model):
    service: str
    last_heartbeat: Timestamp | None = None
    state: str


class QueueDepth(Model):
    stream: str
    consumer: str
    pending: NonNegative
    ack_pending: NonNegative
    redelivered: NonNegative


class DiskUsage(Model):
    path: str
    total_bytes: NonNegative
    free_bytes: NonNegative


class GpuState(Model):
    holder: str | None = None
    night_window: str
    in_night_window: bool


class MissedJob(Model):
    name: str
    missed_runs: NonNegative
    misfire: str
    action: str


class WakeSummary(Model):
    at: Timestamp
    down_since: Timestamp
    downtime_s: int
    chats_catching_up: NonNegative
    missed_jobs: list[MissedJob] = Field(default_factory=list[MissedJob])


class StatusReport(Model):
    at: Timestamp
    uptime_s: int
    services: list[ServiceHealth]
    collector: CollectorStatus | None = None
    collector_seen_at: Timestamp | None = None
    queues: list[QueueDepth] = Field(default_factory=list[QueueDepth])
    disk: DiskUsage | None = None
    gpu: GpuState
    last_wake: WakeSummary | None = None
    failed_jobs_24h: int = 0


# --- chats ---


class ChatView(Model):
    reference: str
    name: str | None = None
    chat_id: int | None = None
    title: str | None = None
    username: str | None = None
    kind: str | None = None
    enabled: bool
    local_only: bool
    tags: list[str] = Field(default_factory=list[str])
    lang_hint: str | None = None
    messages: int = 0
    first_at: Timestamp | None = None
    last_at: Timestamp | None = None
    phase: str | None = None
    paused: bool = False
    lag_s: int | None = None
    resolution: str | None = None


class AddChat(Model):
    reference: str
    name: str | None = None
    tags: list[str] = Field(default_factory=list[str])
    local_only: bool | None = None
    lang_hint: str | None = None


class UpdateChat(Model):
    enabled: bool | None = None
    local_only: bool | None = None
    tags: list[str] | None = None
    lang_hint: str | None = None
    name: str | None = None


class TrimRequest(Model):
    percent: int = Field(ge=0, le=100)
    chat: str | None = None
    confirm: bool = False


class CheckRequest(Model):
    repair: bool = False


class RecheckRequest(Model):
    days: NonNegative | None = None


# --- telegram ---


class LoginStart(Model):
    phone: str


class LoginCode(Model):
    """The bot sends the code with separators (`1 2 3 4 5`): Telegram voids a code that is
    itself sent as a message. The control API removes them."""

    code: str


class LoginPassword(Model):
    """Only `hdctl` sends this; the bot never asks for the second password (F-COL-5)."""

    password: str


class LoginState(Model):
    step: str
    problem: str | None = None


# --- digests ---


class DigestItemView(Model):
    no: NonNegative
    rubric: str
    title: str
    body: str
    links: list[str] = Field(default_factory=list[str])
    score: float = 0.0
    removed: bool = False


class DigestView(Model):
    id: int
    status: DigestStatus
    target: str
    period_from: Timestamp
    period_to: Timestamp
    content_md: str | None = None
    items: list[DigestItemView] = Field(default_factory=list[DigestItemView])
    model: str | None = None
    created_at: Timestamp
    decided_at: Timestamp | None = None
    publish_at: Timestamp | None = None
    published_ids: list[int] = Field(default_factory=list[int])
    telegraph_url: str | None = None


class BuildDigest(Model):
    period: str | None = None
    target: str | None = None
    chat_tags: list[str] = Field(default_factory=list[str])
    chats: list[str] = Field(default_factory=list[str])
    style: str | None = None


class RewriteDigest(Model):
    item_no: NonNegative | None = None
    instructions: str | None = None


class EditDigest(Model):
    content_md: str


class DigestFeedback(Model):
    item_no: NonNegative
    verdict: str


class DigestPublished(Model):
    message_ids: list[int]
    telegraph_url: str | None = None


class DigestModeView(Model):
    mode: DigestMode
    auto_publish_after_hours: NonNegative


class DigestRendering(Model):
    parts_html: list[str]
    telegraph_title: str | None = None
    telegraph_nodes: JsonValue = None


# --- other ---


class JobView(Model):
    name: str
    cron: str
    timezone: str
    enabled: bool
    misfire: str
    last_run_at: Timestamp | None = None
    next_run_at: Timestamp | None = None
    last_result: str | None = None


class ReindexRequest(Model):
    chat: str | None = None
    from_: str | None = Field(default=None, alias="from")


class BackupVolumeView(Model):
    number: NonNegative
    file: str
    bytes: NonNegative
    sha256: str


class LogArchiveResult(Model):
    outcome: str
    id: str | None = None
    folder: str | None = None
    volumes: NonNegative = 0
    files: NonNegative = 0
    lines: NonNegative = 0
    bytes: NonNegative = 0
    kept: NonNegative = 0
    reason: str | None = None


class BackupResult(Model):
    id: str
    folder: str
    volumes: list[BackupVolumeView] = Field(default_factory=list[BackupVolumeView])
    pieces: NonNegative
    rows: NonNegative
    bytes: NonNegative
    took_s: float
    kept: NonNegative
    logs: LogArchiveResult


class BackupSummary(Model):
    id: str
    started_at: Timestamp
    finished_at: Timestamp
    volumes: NonNegative
    bytes: NonNegative
    server_version: str


class BackupList(Model):
    postgres: list[BackupSummary] = Field(default_factory=list[BackupSummary])
    logs: list[BackupSummary] = Field(default_factory=list[BackupSummary])


class BackupCheckRequest(Model):
    id: str | None = None


class BackupCheckResult(Model):
    id: str
    ok: bool
    volumes: NonNegative
    pieces: NonNegative
    tables: NonNegative
    rows: NonNegative
    took_s: float
    failures: list[str] = Field(default_factory=list[str])


class MediaStatusCount(Model):
    kind: str
    status: str
    count: int


class RecentError(Model):
    at: Timestamp
    stage: str
    key: str
    error: str


class MediaQueues(Model):
    queues: list[QueueDepth] = Field(default_factory=list[QueueDepth])
    by_status: list[MediaStatusCount] = Field(default_factory=list[MediaStatusCount])
    links_by_status: list[MediaStatusCount] = Field(default_factory=list[MediaStatusCount])
    recent_errors: list[RecentError] = Field(default_factory=list[RecentError])


class UsageRow(Model):
    provider: str
    model_group: str
    requests: int
    prompt_tokens: int
    completion_tokens: int
    failures: int


class UsageReport(Model):
    from_: Timestamp = Field(alias="from")
    to: Timestamp
    rows: list[UsageRow] = Field(default_factory=list[UsageRow])


class InterestTopicView(Model):
    name: str
    description: str
    positive: list[str] = Field(default_factory=list[str])
    negative: list[str] = Field(default_factory=list[str])
    learned_positive: NonNegative = 0
    learned_negative: NonNegative = 0


class InterestsView(Model):
    threshold: float
    topics: list[InterestTopicView] = Field(default_factory=list[InterestTopicView])


class AddInterestExample(Model):
    topic: str
    text: str
    polarity: str


class LogLines(Model):
    service: str
    lines: list[str] = Field(default_factory=list[str])


class SettingsPatch(Model):
    digest_mode: DigestMode | None = None
    auto_publish_after_hours: NonNegative | None = None
    default_target: str | None = None
    relevance_threshold: float | None = None


class SettingsView(Model):
    timezone: str
    digest_mode: DigestMode
    auto_publish_after_hours: NonNegative
    default_target: str
    relevance_threshold: float
    schedules: list[JobView] = Field(default_factory=list[JobView])


class AuditRecord(Model):
    action: str
    params: JsonValue = Field(default_factory=dict[str, JsonValue])
    result: str


# --- agent ---


class AskRequest(Model):
    question: str
    period: str | None = None
    chats: list[str] = Field(default_factory=list[str])
    tags: list[str] = Field(default_factory=list[str])
    conversation_id: str | None = None
    fresh: bool = False


class Citation(Model):
    n: NonNegative
    chat_id: int
    msg_id: int
    chat_title: str
    date: Timestamp
    link: str | None = None
    snippet: str = ""


class AskResponse(Model):
    conversation_id: str
    answer_md: str
    citations: list[Citation] = Field(default_factory=list[Citation])
    unverified_citations: list[str] = Field(default_factory=list[str])
    model: str
    cached: bool = False
    tool_calls: NonNegative = 0
    took_ms: NonNegative = 0


class ToolCallRequest(Model):
    args: JsonValue = Field(default_factory=dict[str, JsonValue])


class ToolCallResponse(Model):
    tool: str
    result: JsonValue
    truncated: bool = False
    took_ms: NonNegative = 0


class SearchHit(Model):
    chat_id: int
    chat_title: str
    msg_id: int
    date: Timestamp
    snippet: str
    link: str | None = None
    kind: str = "text"
    copies: int = 1
    copy_chats: int = 1
    score: float = 0.0


class ResolvedPeriodView(Model):
    from_: Timestamp = Field(alias="from")
    to: Timestamp
    label: str


class SearchPage(Model):
    hits: list[SearchHit] = Field(default_factory=list[SearchHit])
    total_estimate: int | None = None
    period: ResolvedPeriodView | None = None
    took_ms: NonNegative = 0


class HotItem(Model):
    item_type: str
    item_id: str
    title: str
    score: float
    messages: int
    authors: int
    chats: list[str] = Field(default_factory=list[str])
    z_trend: float | None = None
    sample_links: list[str] = Field(default_factory=list[str])


# --- cleanup (Q72 item 6) ---

CLEANUP_PHRASE: Final = "УДАЛИТЬ ВСЁ"


class CleanupTarget(StrEnum):
    DATABASE = "database"
    LOGS = "logs"
    BACKUPS = "backups"
    ARCHIVE = "archive"
    EXPORTS = "exports"


class Consequence:
    DATABASE_IS_REBUILT_FROM_ARCHIVE: Final = "database_is_rebuilt_from_archive"
    SEARCH_EMPTY_UNTIL_REINDEXED: Final = "search_empty_until_reindexed"
    ENRICHMENT_IS_REDONE: Final = "enrichment_is_redone"
    DIGESTS_AND_CONVERSATIONS_LOST: Final = "digests_and_conversations_lost"
    SEARCH_LOSES_OLD_MESSAGES: Final = "search_loses_old_messages"
    OLD_MESSAGES_ONLY_IN_DATABASE: Final = "old_messages_only_in_database"
    COLLECTION_RESTARTS_FROM_TELEGRAM: Final = "collection_restarts_from_telegram"
    COLLECTOR_RESTARTS: Final = "collector_restarts"
    NO_BACKUP_LEFT: Final = "no_backup_left"
    NO_WAY_BACK: Final = "no_way_back"
    OLD_LOGS_LOST: Final = "old_logs_lost"
    CONTAINER_LOGS_STAY: Final = "container_logs_stay"
    EXPORTS_LOST: Final = "exports_lost"


def normalise_phrase(text: str) -> str:
    return " ".join(text.split()).upper().replace("Ё", "Е")


def phrase_matches(typed: str) -> bool:
    return normalise_phrase(typed) == normalise_phrase(CLEANUP_PHRASE)


class CleanupTargetView(Model):
    target: CleanupTarget
    bytes: NonNegative
    items: NonNegative
    effect: str
    error: str | None = None


class CleanupOverview(Model):
    targets: list[CleanupTargetView] = Field(default_factory=list[CleanupTargetView])
    busy: bool = False


class CleanupPrepareRequest(Model):
    targets: list[CleanupTarget]


class CleanupPlan(Model):
    token: str
    expires_at: Timestamp
    remove: list[CleanupTargetView] = Field(default_factory=list[CleanupTargetView])
    keep: list[CleanupTargetView] = Field(default_factory=list[CleanupTargetView])
    consequences: list[str] = Field(default_factory=list[str])
    needs_phrase: bool = False
    phrase: str | None = None


class CleanupRunRequest(Model):
    token: str
    phrase: str | None = None


class CleanupStepResult(Model):
    target: CleanupTarget
    outcome: str
    items: NonNegative = 0
    bytes: NonNegative = 0
    reason: str | None = None


class CleanupResult(Model):
    outcome: str
    steps: list[CleanupStepResult] = Field(default_factory=list[CleanupStepResult])
    took_s: float = 0.0
