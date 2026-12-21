"""Shared test doubles and sample data for homedeck_common's tests. Invented data only."""

import asyncio
import contextlib
import io
import json
import re
from collections.abc import Generator
from datetime import UTC, datetime, timedelta
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import asyncpg
import structlog
from structlog.testing import capture_logs
from structlog.typing import EventDict

from homedeck_common.logging import configure_logging
from homedeck_common.machine import Gpu, Machine
from homedeck_common.spending import ChainOutcome, ChainRecord, UsageRecord

SHA = "a" * 64
NOW = datetime(2026, 12, 20, 15, 4, 5, tzinfo=UTC)
NOW_TEXT = "2026-12-20T15:04:05Z"


class FakeNatsMsg:
    """Stands in for `nats.aio.msg.Msg`: records the order of acknowledgement calls."""

    def __init__(
        self,
        data: bytes = b"{}",
        subject: str = "digest.draft",
        delivered: int = 1,
        journal: list[str] | None = None,
    ) -> None:
        self.data = data
        self.subject = subject
        self.metadata = SimpleNamespace(num_delivered=delivered)
        self.calls: list[tuple[str, Any]] = []
        self.journal = journal if journal is not None else []
        self.fail_on: dict[str, Exception] = {}

    async def _record(self, name: str, value: Any = None) -> None:
        self.calls.append((name, value))
        self.journal.append(name)
        if name in self.fail_on:
            raise self.fail_on[name]

    async def ack(self) -> None:
        await self._record("ack")

    async def nak(self, delay: float | None = None) -> None:
        await self._record("nak", delay)

    async def term(self) -> None:
        await self._record("term")

    async def in_progress(self) -> None:
        await self._record("in_progress")

    @property
    def names(self) -> list[str]:
        return [name for name, _ in self.calls]


class FakeBus:
    """What `_process` and `run_consumer` need of a `Bus`."""

    def __init__(self, js: Any = None, connected: bool = True) -> None:
        self.alerts: list[tuple[Any, ...]] = []
        self.alert_error: Exception | None = None
        self.jetstream = js
        self.is_connected = connected

    async def alert(self, level: Any, code: str, message: str, details: Any = None) -> None:
        self.alerts.append((level, code, message, details))
        if self.alert_error is not None:
            raise self.alert_error


class RecordingSink:
    def __init__(self) -> None:
        self.records: list[tuple[str, str, bytes, str, int]] = []
        self.error: Exception | None = None

    async def record(
        self, stream: str, subject: str, payload: bytes, error: str, attempts: int
    ) -> None:
        self.records.append((stream, subject, payload, error, attempts))
        if self.error is not None:
            raise self.error


@contextlib.contextmanager
def captured_logs(monkeypatch: Any, module: Any) -> Generator[list[EventDict]]:
    """Captures what `module.log` emits, whatever structlog's caching did to the old logger."""
    with capture_logs() as entries:
        monkeypatch.setattr(module, "log", structlog.get_logger("test"))
        yield entries


def envelope_bytes(
    payload: dict[str, Any], kind: str = "digest.draft", event_id: str = "01TEST"
) -> bytes:
    return json.dumps(
        {"v": 1, "id": event_id, "type": kind, "ts": NOW_TEXT, "source": "test", "payload": payload}
    ).encode()


MEDIA_REF = {
    "chat_id": -1001,
    "msg_id": 7,
    "date": NOW_TEXT,
    "sha256": SHA,
    "media_type": "voice",
}
LINK_RESULT = {
    "url_hash": SHA,
    "url": "https://example.com/a",
    "final_url": None,
    "domain": "example.com",
    "status": "ok",
    "content_type": "text/html",
    "title": "A page",
    "text": "Body",
    "lang": "en",
    "fetched_at": NOW_TEXT,
    "extractor": "trafilatura",
    "error": None,
}

CHAT_VIEW = {
    "reference": "@example_chat",
    "name": "example",
    "chat_id": -1001234567890,
    "title": "Example chat",
    "username": "example_chat",
    "kind": "supergroup",
    "enabled": True,
    "local_only": False,
    "tags": ["banks"],
    "lang_hint": "es",
    "messages": 10,
    "first_at": NOW_TEXT,
    "last_at": NOW_TEXT,
    "phase": "live",
    "paused": False,
    "lag_s": 3,
    "resolution": None,
}
COLLECTOR_CHAT = {
    "chat_id": -1001234567890,
    "title": "Example chat",
    "phase": "live",
    "last_id": 99,
    "records": 10,
    "newest_date": NOW_TEXT,
    "oldest_date": NOW_TEXT,
    "paused": False,
    "error": None,
    "last_contact_at": NOW_TEXT,
    "last_recheck_at": None,
    "backfill_kind": "none",
    "backfill_progress": None,
    "possible_loss_since": None,
}
COLLECTOR_STATUS = {
    "at": NOW_TEXT,
    "run_state": "running",
    "chats": [COLLECTOR_CHAT],
    "disk": {"free_bytes": 10, "low_bytes": 5, "high_bytes": 20},
    "flood_waits": [{"chat_id": 1, "seconds": 30}],
    "warnings": ["w"],
    "library": [{"reference": "@example_chat", "status": "ok", "chat_id": 1}],
    "library_synced": True,
}
STATUS_REPORT = {
    "at": NOW_TEXT,
    "uptime_s": 3700,
    "services": [{"service": "bot", "last_heartbeat": NOW_TEXT, "state": "up"}],
    "collector": COLLECTOR_STATUS,
    "collector_seen_at": NOW_TEXT,
    "queues": [
        {
            "stream": "MSG",
            "consumer": "enricher-msg",
            "pending": 3,
            "ack_pending": 1,
            "redelivered": 0,
        }
    ],
    "disk": {"path": "/data", "total_bytes": 1000, "free_bytes": 400},
    "gpu": {"holder": None, "night_window": "01:00-07:00", "in_night_window": False},
    "last_wake": {
        "at": NOW_TEXT,
        "down_since": NOW_TEXT,
        "downtime_s": 60,
        "chats_catching_up": 2,
        "missed_jobs": [
            {"name": "digest", "missed_runs": 1, "misfire": "run_once", "action": "ran"}
        ],
    },
    "failed_jobs_24h": 2,
}
DIGEST_ITEM = {
    "no": 1,
    "rubric": "Главное",
    "title": "Title",
    "body": "Body",
    "links": ["https://t.me/example_chat/5"],
    "score": 1.5,
    "removed": False,
}
DIGEST_VIEW = {
    "id": 12,
    "status": "draft",
    "target": "@digest_channel",
    "period_from": NOW_TEXT,
    "period_to": NOW_TEXT,
    "content_md": "# md",
    "items": [DIGEST_ITEM],
    "model": "smart",
    "created_at": NOW_TEXT,
    "decided_at": None,
    "publish_at": None,
    "published_ids": [],
    "telegraph_url": None,
}
JOB_VIEW = {
    "name": "digest_weekly",
    "cron": "0 0 10 * * Sun",
    "timezone": "America/Montevideo",
    "enabled": True,
    "misfire": "run_once",
    "last_run_at": NOW_TEXT,
    "next_run_at": NOW_TEXT,
    "last_result": "ok",
}
ACCEPTED = {"accepted": True, "detail": None, "job_id": "01JOB"}
SEARCH_HIT = {
    "chat_id": -1001,
    "chat_title": "Example chat",
    "msg_id": 5,
    "date": NOW_TEXT,
    "snippet": "a «match» here",
    "link": "https://t.me/example_chat/5",
    "kind": "text",
    "copies": 1,
    "copy_chats": 1,
    "score": 0.5,
}


class Recorder:
    """Answers every HTTP request with the next queued response and keeps the requests.
    The last queued response repeats."""

    def __init__(self) -> None:
        import httpx

        self._httpx = httpx
        self.requests: list[Any] = []
        self.queue: list[Any] = []

    def add(self, status: int = 200, json: Any = None, content: bytes | None = None) -> None:
        httpx = self._httpx
        if content is not None:
            self.queue.append(httpx.Response(status, content=content))
        elif json is None:
            self.queue.append(httpx.Response(status))
        else:
            self.queue.append(httpx.Response(status, json=json))

    def fail(self, error: Exception) -> None:
        self.queue.append(error)

    def handle(self, request: Any) -> Any:
        self.requests.append(request)
        item = self.queue.pop(0) if len(self.queue) > 1 else self.queue[0]
        if isinstance(item, Exception):
            raise item
        return item

    @property
    def last(self) -> Any:
        return self.requests[-1]


LOG_CONTRACTS = Path(__file__).resolve().parents[3] / "contracts" / "logging"
LOG_LINE_SCHEMA: dict[str, Any] = json.loads(
    (LOG_CONTRACTS / "log-line.schema.json").read_text(encoding="utf-8")
)
GUARD_CONTRACT: dict[str, Any] = json.loads(
    (LOG_CONTRACTS / "guard.json").read_text(encoding="utf-8")
)
TS_SHAPE = re.compile(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{6}Z")


def check_line(line: dict[str, Any]) -> None:
    """The line against `log-line.schema.json`, by hand: required keys, the type or the
    choices of each property it describes, and the shape of the instant."""
    for name in LOG_LINE_SCHEMA["required"]:
        assert name in line, f"missing `{name}`"
    for name, rule in LOG_LINE_SCHEMA["properties"].items():
        if name not in line:
            continue
        value = line[name]
        if "enum" in rule:
            assert value in rule["enum"], f"`{name}` = {value!r}"
        elif rule["type"] == "string":
            assert isinstance(value, str), f"`{name}` is not text"
        elif rule["type"] == "integer":
            assert isinstance(value, int)
            assert not isinstance(value, bool)
            assert value >= rule.get("minimum", value)
    assert TS_SHAPE.fullmatch(line["ts"]), line["ts"]
    assert datetime.fromisoformat(line["ts"]).utcoffset() == timedelta(0)


class Logs:
    """A service's logger writing into a buffer, and the lines it wrote."""

    def __init__(self, directory: Path) -> None:
        self.directory = directory
        self.stream = io.StringIO()
        self.environ: dict[str, str] = {}

    @property
    def server_toml(self) -> Path:
        return self.directory / "server.toml"

    def start(self, service: str = "svc", *, toml: str | None = None, **env: str) -> None:
        if toml is not None:
            self.server_toml.write_text(toml, encoding="utf-8")
        self.environ = {"HOMEDECK_CONFIG_DIR": str(self.directory), **env}
        configure_logging(service, self.environ, stream=self.stream)

    def lines(self) -> list[dict[str, Any]]:
        text = self.stream.getvalue()
        return [json.loads(line) for line in text.splitlines() if line.strip()]

    def messages(self) -> list[str]:
        return [line["msg"] for line in self.lines()]

    def last(self) -> dict[str, Any]:
        return self.lines()[-1]


WITH_LOCAL = Machine(cpus=4, memory_mb=16_000, gpu=Gpu("RTX 3050", 4096), local_model=True)
CLOUD_ONLY = Machine(cpus=4, memory_mb=8_000, gpu=None, local_model=False)


class MemoryLedger:
    def __init__(self) -> None:
        self.usage: list[UsageRecord] = []
        self.chain: list[ChainRecord] = []
        self.broken = False
        self.fail_writes = False

    async def used_tokens(self, day: str, alias: str) -> int:
        if self.broken:
            raise OSError("the ledger is down")
        return sum(
            record.tokens_in + record.tokens_out
            for record in self.usage
            if record.day == day and record.alias == alias
        )

    async def add_usage(self, record: UsageRecord) -> None:
        await asyncio.sleep(0)
        if self.fail_writes:
            raise asyncpg.PostgresError("down")
        self.usage.append(record)

    async def note_chain(self, record: ChainRecord) -> None:
        self.chain.append(record)

    def outcomes(self) -> list[ChainOutcome]:
        return [record.outcome for record in self.chain]
