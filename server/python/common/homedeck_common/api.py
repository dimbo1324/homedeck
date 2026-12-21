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


class MarkdownExportResult(Model):
    written: int
    unchanged: int
    failed: int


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
    version: str = ""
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
    wait_seconds: NonNegative | None = None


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
    title: str | None = None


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


class DigestModeUpdate(Model):
    mode: DigestMode
    auto_publish_after_hours: NonNegative | None = None
    confirm: bool = False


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
    reason: str | None = None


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
    confirm: bool = False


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
    answer_id: int
    answer_md: str
    citations: list[Citation] = Field(default_factory=list[Citation])
    unverified_citations: list[str] = Field(default_factory=list[str])
    model: str
    cached: bool = False
    tool_calls: NonNegative = 0
    took_ms: NonNegative = 0


class Rating(StrEnum):
    UP = "up"
    DOWN = "down"


class RateAction(StrEnum):
    """A button the owner pressed: `up` and `down` toggle, `none` withdraws."""

    UP = "up"
    DOWN = "down"
    WITHDRAW = "none"


class RateRequest(Model):
    rating: RateAction


class RateResponse(Model):
    answer_id: int
    rating: Rating | None = None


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
    link_public: bool = False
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
    offline_parts: list[int] = Field(default_factory=list[int])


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
    offline_parts: list[int] = Field(default_factory=list[int])


# --- storage in parts (docs/storage-parts.md) ---

STORAGE_KINDS: Final = ("archive", "backups", "exports")


class StoragePartView(Model):
    number: int
    host_path: str = ""
    attached: bool
    online: bool
    active_for: list[str] = Field(default_factory=list[str])
    opened_at: Timestamp | None = None
    chats: int = 0
    messages: int = 0
    bytes: int = 0
    first_at: Timestamp | None = None
    last_at: Timestamp | None = None
    last_seen_at: Timestamp | None = None
    offline_since: Timestamp | None = None


class StorageOverview(Model):
    installation: str = ""
    parts: list[StoragePartView] = Field(default_factory=list[StoragePartView])
    busy: bool = False


class StorageSwitchPrepareRequest(Model):
    number: int
    only: list[str] = Field(default_factory=list[str])


class StorageSwitchPlan(Model):
    token: str
    expires_at: Timestamp
    number: int
    kinds: list[str] = Field(default_factory=list[str])
    consequences: list[str] = Field(default_factory=list[str])


class StorageSwitchRunRequest(Model):
    token: str


class StorageSwitchStep(Model):
    kind: str
    outcome: str
    reason: str | None = None
    chats: int = 0
    files: int = 0
    bytes: int = 0


class StorageSwitchResult(Model):
    outcome: str
    number: int
    steps: list[StorageSwitchStep] = Field(default_factory=list[StorageSwitchStep])
    took_s: float = 0.0
    collector_may_finish: bool = False


# --- reports (Q73 items 1 and 11) ---

ALERT_CODE_REPORT_MORNING: Final = "report_morning"
ALERT_CODE_REPORT_WEEKLY: Final = "report_weekly"
ALERT_CODE_SPENDING_WARN: Final = "spending_warn"
ALERT_CODE_SPENDING_LIMIT: Final = "spending_limit"
ALERT_CODE_MODELS_EXHAUSTED: Final = "models_exhausted"
ALERT_CODE_MODELS_RECOVERED: Final = "models_recovered"


class ReportKind(StrEnum):
    MORNING = "morning"
    WEEKLY = "weekly"


class Verdict(StrEnum):
    FINE = "fine"
    LOOK = "look"


class Finding(Model):
    code: str
    subject: str | None = None
    value: float | None = None


class NameCount(Model):
    name: str
    count: int


class VolumeFigure(Model):
    volume: str
    roles: list[str] = Field(default_factory=list[str])
    total_bytes: NonNegative
    free_bytes: NonNegative
    free_percent: float


class BackupFigure(Model):
    last_at: Timestamp | None = None
    last_bytes: NonNegative | None = None
    last_result: str | None = None
    kept: NonNegative = 0


class RestoreFigure(Model):
    last_at: Timestamp | None = None
    ok: bool | None = None


class FailureFigure(Model):
    failed_jobs: int = 0
    alerts: list[NameCount] = Field(default_factory=list[NameCount])
    processes: list[NameCount] = Field(default_factory=list[NameCount])


class CollectedFigure(Model):
    messages: int = 0
    chats: int = 0


class NextJob(Model):
    name: str
    at: Timestamp


class SpendingStatus(StrEnum):
    FREE = "free"
    UNLIMITED = "unlimited"
    OK = "ok"
    WARNING = "warning"
    LIMIT_REACHED = "limit_reached"


class ChainState(StrEnum):
    OK = "ok"
    DEGRADED = "degraded"
    EXHAUSTED = "exhausted"


class ModelUse(Model):
    model: str = ""
    calls: int
    tokens: int


class AliasSpending(Model):
    alias: str
    paid: bool
    limit: NonNegative | None = None
    tokens_in: int = 0
    tokens_out: int = 0
    calls: int = 0
    estimated_calls: int = 0
    estimated_tokens: int = 0
    percent: float | None = None
    status: SpendingStatus
    refused: int = 0
    models: list[ModelUse] = Field(default_factory=list[ModelUse])


class ChainFigure(Model):
    alias: str
    state: ChainState
    clean: int = 0
    degraded: int = 0
    exhausted: int = 0


class SecretView(Model):
    name: str
    verdict: str
    since: str | None = None
    expires_on: str | None = None
    days_left: int | None = None


class SecretsReport(Model):
    checked_at: Timestamp | None = None
    secrets: list[SecretView] = Field(default_factory=list[SecretView])


class BotTokenReport(Model):
    verdict: str


class SpendingReport(Model):
    at: Timestamp
    day: str
    zone: str
    warn_percent: int
    aliases: list[AliasSpending] = Field(default_factory=list[AliasSpending])
    chains: list[ChainFigure] = Field(default_factory=list[ChainFigure])


class SpendingWeek(Model):
    alias: str
    tokens: int
    days_warned: NonNegative = 0
    days_at_limit: NonNegative = 0
    refused: int = 0
    degraded: int = 0
    exhausted: int = 0


class MorningReport(Model):
    at: Timestamp
    verdict: Verdict
    reasons: list[Finding] = Field(default_factory=list[Finding])
    services: list[ServiceHealth] = Field(default_factory=list[ServiceHealth])
    volumes: list[VolumeFigure] = Field(default_factory=list[VolumeFigure])
    backup: BackupFigure = Field(default_factory=BackupFigure)
    restore_check: RestoreFigure = Field(default_factory=RestoreFigure)
    failures: FailureFigure = Field(default_factory=FailureFigure)
    queues: list[QueueDepth] = Field(default_factory=list[QueueDepth])
    collected: CollectedFigure = Field(default_factory=CollectedFigure)
    models_known: bool = True
    models: list[UsageRow] = Field(default_factory=list[UsageRow])
    spending: SpendingReport | None = None
    next_jobs: list[NextJob] = Field(default_factory=list[NextJob])


class ProcessSpeed(Model):
    process: str
    label: str
    runs: int
    p50_ms: NonNegative
    p95_ms: NonNegative
    previous_p95_ms: NonNegative | None = None
    ratio: float | None = None


class FailureStat(Model):
    process: str
    error: str = ""
    count: int
    runs: int
    percent: float


class UsageRanking(Model):
    most: list[NameCount] = Field(default_factory=list[NameCount])
    never: list[str] = Field(default_factory=list[str])
    idle: list[str] = Field(default_factory=list[str])


class ModelWeek(Model):
    alias: str
    calls: int
    failed: int
    fallbacks: int
    tokens_in: int
    tokens_out: int
    p50_ms: NonNegative
    p95_ms: NonNegative
    previous_tokens: int | None = None


class RatingGroup(Model):
    alias: str
    cached: bool
    up: int
    down: int
    good_percent: float | None = None


class RatingsWeek(Model):
    up: int = 0
    down: int = 0
    good_percent: float | None = None
    previous_up: int = 0
    previous_down: int = 0
    previous_good_percent: float | None = None
    answers: int = 0
    groups: list[RatingGroup] = Field(default_factory=list[RatingGroup])


class GrowthLine(Model):
    subject: str
    current: int
    previous: int | None = None
    change_percent: float | None = None


class DiskForecast(Model):
    volume: str
    free_bytes: NonNegative
    lost_per_day: int
    days_left: NonNegative | None = None


class WeeklyReport(Model):
    at: Timestamp
    week_from: Timestamp
    week_to: Timestamp
    history_days: NonNegative
    enough_history: bool
    slowest: list[ProcessSpeed] = Field(default_factory=list[ProcessSpeed])
    slower: list[ProcessSpeed] = Field(default_factory=list[ProcessSpeed])
    failures: list[FailureStat] = Field(default_factory=list[FailureStat])
    new_failures: list[FailureStat] = Field(default_factory=list[FailureStat])
    tools: UsageRanking = Field(default_factory=UsageRanking)
    commands: UsageRanking = Field(default_factory=UsageRanking)
    presets: UsageRanking = Field(default_factory=UsageRanking)
    models: list[ModelWeek] = Field(default_factory=list[ModelWeek])
    ratings: RatingsWeek = Field(default_factory=RatingsWeek)
    spending: list[SpendingWeek] = Field(default_factory=list[SpendingWeek])
    growth: list[GrowthLine] = Field(default_factory=list[GrowthLine])
    disk_forecasts: list[DiskForecast] = Field(default_factory=list[DiskForecast])
    observations: list[Finding] = Field(default_factory=list[Finding])
