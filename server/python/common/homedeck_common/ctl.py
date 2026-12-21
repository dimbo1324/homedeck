"""The collector's command protocol over core NATS (`ctl.rs`): request on
`ctl.collector.<command>`, one JSON reply. The control API is the only caller; a phone number,
a code and a password travel in a request body and nowhere else."""

from typing import Annotated, Final, Literal

from pydantic import Field, TypeAdapter

from homedeck_common.events import Model, NonNegative, Timestamp


class Commands:
    STATUS: Final = "status"
    PAUSE: Final = "pause"
    RESUME: Final = "resume"
    RECHECK: Final = "recheck"
    REFETCH: Final = "refetch"
    BACKFILL_DEEPER: Final = "backfill_deeper"
    TRIM: Final = "trim"
    CHECK: Final = "check"
    RELOAD_LIBRARY: Final = "reload_library"
    LOGIN_START: Final = "login_start"
    LOGIN_CODE: Final = "login_code"
    LOGIN_PASSWORD: Final = "login_password"  # noqa: S105
    LOGOUT: Final = "logout"
    LIST_DIALOGS: Final = "list_dialogs"
    WIPE_ARCHIVE: Final = "wipe_archive"
    STORAGE_SWITCH: Final = "storage_switch"


class CollectorRequest(Model):
    chat_id: int | None = None
    days: NonNegative | None = None
    number: NonNegative | None = None
    percent: NonNegative | None = None
    repair: bool = False
    phone: str | None = None
    code: str | None = None
    password: str | None = None
    actor: str


class CheckIssueWire(Model):
    chat_id: int | None = None
    part: str | None = None
    kind: str
    detail: str
    repaired: bool


class DialogWire(Model):
    chat_id: int
    title: str
    username: str | None = None
    kind: str
    members: NonNegative | None = None


class CollectorChat(Model):
    chat_id: int
    title: str
    phase: str
    last_id: int
    records: NonNegative
    newest_date: Timestamp | None = None
    oldest_date: Timestamp | None = None
    paused: bool
    error: str | None = None
    last_contact_at: Timestamp | None = None
    last_recheck_at: Timestamp | None = None
    backfill_kind: str
    backfill_progress: float | None = None
    possible_loss_since: Timestamp | None = None


class DiskWire(Model):
    free_bytes: NonNegative
    low_bytes: NonNegative
    high_bytes: NonNegative


class FloodWaitWire(Model):
    chat_id: int
    seconds: NonNegative


class LibraryEntryWire(Model):
    reference: str
    status: str
    chat_id: int | None = None


class CollectorStatus(Model):
    at: Timestamp
    run_state: str
    chats: list[CollectorChat]
    disk: DiskWire | None = None
    flood_waits: list[FloodWaitWire] = Field(default_factory=list[FloodWaitWire])
    warnings: list[str] = Field(default_factory=list[str])
    library: list[LibraryEntryWire] = Field(default_factory=list[LibraryEntryWire])
    library_synced: bool = False


class ReplyDone(Model):
    outcome: Literal["done"] = "done"


class ReplyChats(Model):
    outcome: Literal["chats"] = "chats"
    count: NonNegative


class ReplyTrimmed(Model):
    outcome: Literal["trimmed"] = "trimmed"
    parts_deleted: NonNegative
    records_trimmed: NonNegative
    freed_bytes: NonNegative


class ReplyWiped(Model):
    outcome: Literal["wiped"] = "wiped"
    chats: NonNegative
    files: NonNegative
    bytes: NonNegative
    offline_parts: list[NonNegative] = Field(default_factory=list[NonNegative])


class ReplySwitched(Model):
    outcome: Literal["switched"] = "switched"
    number: NonNegative
    chats: NonNegative
    files: NonNegative
    bytes: NonNegative
    skipped_folders: NonNegative


class ReplyChecked(Model):
    outcome: Literal["checked"] = "checked"
    issues: list[CheckIssueWire]


class ReplyLogin(Model):
    outcome: Literal["login"] = "login"
    step: str
    problem: str | None = None
    wait_seconds: NonNegative | None = None


class ReplyDialogs(Model):
    outcome: Literal["dialogs"] = "dialogs"
    dialogs: list[DialogWire]


class ReplyStatus(Model):
    outcome: Literal["status"] = "status"
    status: CollectorStatus


class ReplyError(Model):
    outcome: Literal["error"] = "error"
    code: str
    message: str


CollectorReply = Annotated[
    ReplyDone
    | ReplyChats
    | ReplyTrimmed
    | ReplyWiped
    | ReplySwitched
    | ReplyChecked
    | ReplyLogin
    | ReplyDialogs
    | ReplyStatus
    | ReplyError,
    Field(discriminator="outcome"),
]
COLLECTOR_REPLY_ADAPTER = TypeAdapter(CollectorReply)
