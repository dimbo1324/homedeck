"""Doubles for the bot's tests: a Bot that records every API call instead of sending it, and
factories for aiogram messages and callbacks. Invented data only."""

import itertools
import json
from datetime import UTC, datetime
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import create_autospec
from zoneinfo import ZoneInfo

from aiogram import Bot
from aiogram.fsm.context import FSMContext
from aiogram.fsm.storage.base import StorageKey
from aiogram.fsm.storage.memory import MemoryStorage
from aiogram.methods import (
    AnswerCallbackQuery,
    DeleteMessage,
    EditMessageText,
    SendMessage,
    TelegramMethod,
)
from aiogram.types import CallbackQuery, Chat, Message, Update, User

from homedeck_bot.context import BotContext
from homedeck_bot.presets import PresetStore
from homedeck_bot.stores import (
    ASK_TTL,
    SEARCH_TTL,
    AlertCollapser,
    ConfirmationStore,
    ConversationStore,
    TokenStore,
)
from homedeck_common.api import (
    AskResponse,
    ChatView,
    DigestItemView,
    DigestView,
    SettingsView,
    StatusReport,
)
from homedeck_common.bus import Delivery
from homedeck_common.clients import AgentClient, ControlApiClient
from homedeck_common.settings import DigestMode, ServerConfig

NOW = datetime(2026, 12, 20, 15, 4, 5, tzinfo=UTC)
NOW_TEXT = "2026-12-20T15:04:05Z"
TOKEN = "123456789:" + "A" * 35
OWNER = 1


class FakeBot(Bot):
    """Records every API method; `fail(MethodType, error)` makes the next such call raise."""

    def __init__(self) -> None:
        super().__init__(token=TOKEN)
        self.calls: list[TelegramMethod[Any]] = []
        self._failures: dict[type, list[Exception]] = {}
        self._ids = itertools.count(100)

    def fail(self, method: type, error: Exception) -> None:
        self._failures.setdefault(method, []).append(error)

    async def __call__(
        self, method: TelegramMethod[Any], request_timeout: int | None = None
    ) -> Any:
        self.calls.append(method)
        queue = self._failures.get(type(method))
        if queue:
            raise queue.pop(0)
        if isinstance(method, SendMessage | EditMessageText):
            chat_id = getattr(method, "chat_id", None)
            return Message(
                message_id=next(self._ids),
                date=NOW,
                chat=Chat(id=chat_id if isinstance(chat_id, int) else 0, type="private"),
                text=getattr(method, "text", None),
            )
        return True

    def of(self, kind: type) -> list[Any]:
        return [call for call in self.calls if isinstance(call, kind)]

    @property
    def sent(self) -> list[SendMessage]:
        return self.of(SendMessage)

    @property
    def texts(self) -> list[str]:
        return [call.text for call in self.sent]

    @property
    def deleted(self) -> list[DeleteMessage]:
        return self.of(DeleteMessage)

    @property
    def answers(self) -> list[AnswerCallbackQuery]:
        return self.of(AnswerCallbackQuery)

    @property
    def edits(self) -> list[EditMessageText]:
        return self.of(EditMessageText)


def make_user(user_id: int = OWNER) -> User:
    return User(id=user_id, is_bot=False, first_name="Test")


def make_message(
    bot: Bot, text: str = "/start", user_id: int = OWNER, message_id: int = 1
) -> Message:
    message = Message(
        message_id=message_id,
        date=NOW,
        chat=Chat(id=user_id, type="private"),
        from_user=make_user(user_id),
        text=text,
    )
    return message.as_(bot)


def make_callback(
    bot: Bot, data: str, user_id: int = OWNER, message: Message | None = None
) -> CallbackQuery:
    host = message if message is not None else make_message(bot, "bot message", user_id, 50)
    query = CallbackQuery(
        id="cb1", from_user=make_user(user_id), chat_instance="ci", message=host, data=data
    )
    return query.as_(bot)


def make_update(message: Message | None = None, callback: CallbackQuery | None = None) -> Update:
    return Update(update_id=1, message=message, callback_query=callback)


def make_state(user_id: int = OWNER) -> FSMContext:
    return FSMContext(
        storage=MemoryStorage(), key=StorageKey(bot_id=1, chat_id=user_id, user_id=user_id)
    )


def make_control() -> Any:
    control = create_autospec(ControlApiClient, instance=True)

    def for_actor(_actor: str) -> Any:
        return control

    control.for_actor.side_effect = for_actor
    return control


def make_agent() -> Any:
    agent = create_autospec(AgentClient, instance=True)

    def for_actor(_actor: str) -> Any:
        return agent

    agent.for_actor.side_effect = for_actor
    return agent


def make_ctx(
    bot: Bot,
    redis: Any,
    control: Any,
    agent: Any,
    owners: tuple[int, ...] = (OWNER,),
    presets: PresetStore | None = None,
) -> BotContext:
    return BotContext(
        bot=bot,
        config=ServerConfig(),
        tz=ZoneInfo("UTC"),
        owners=owners,
        control=control,
        agent=agent,
        redis=redis,
        confirmations=ConfirmationStore(redis),
        search_pages=TokenStore(redis, "bot:search", SEARCH_TTL),
        questions=TokenStore(redis, "bot:ask", ASK_TTL),
        conversations=ConversationStore(redis),
        alerts=AlertCollapser(redis),
        presets=presets if presets is not None else PresetStore(Path("no-such-presets.toml")),
    )


# --- sample API objects ---


def chat_view(**changes: Any) -> ChatView:
    data: dict[str, Any] = {
        "reference": "@example_chat",
        "name": "example",
        "chat_id": -1001234567890,
        "title": "Example chat",
        "username": "example_chat",
        "kind": "supergroup",
        "enabled": True,
        "local_only": False,
        "tags": ["banks"],
        "messages": 10,
        "first_at": NOW_TEXT,
        "last_at": NOW_TEXT,
        "phase": "live",
        "paused": False,
        "lag_s": 3,
    }
    data.update(changes)
    return ChatView.model_validate(data)


def item(no: int = 1, removed: bool = False, **changes: Any) -> DigestItemView:
    data: dict[str, Any] = {
        "no": no,
        "rubric": "Главное",
        "title": f"Item {no}",
        "body": "Body",
        "links": ["https://t.me/example_chat/5"],
        "score": 1.5,
        "removed": removed,
    }
    data.update(changes)
    return DigestItemView.model_validate(data)


def digest_view(
    status: str = "draft",
    digest_id: int = 12,
    items: list[DigestItemView] | None = None,
    **changes: Any,
) -> DigestView:
    data: dict[str, Any] = {
        "id": digest_id,
        "status": status,
        "target": "@digest_channel",
        "period_from": NOW_TEXT,
        "period_to": NOW_TEXT,
        "items": [
            i.model_dump(mode="json") for i in (items if items is not None else [item(1), item(2)])
        ],
        "created_at": NOW_TEXT,
    }
    data.update(changes)
    return DigestView.model_validate(data)


def settings_view(
    mode: DigestMode = DigestMode.MANUAL, hours: int = 6, threshold: float = 0.45
) -> SettingsView:
    return SettingsView.model_validate(
        {
            "timezone": "UTC",
            "digest_mode": mode.value,
            "auto_publish_after_hours": hours,
            "default_target": "@digest_channel",
            "relevance_threshold": threshold,
            "schedules": [],
        }
    )


def status_report() -> StatusReport:
    return StatusReport.model_validate(
        {
            "at": NOW_TEXT,
            "uptime_s": 3700,
            "services": [
                {"service": "bot", "last_heartbeat": NOW_TEXT, "state": "up"},
                {"service": "linker", "last_heartbeat": None, "state": "down"},
            ],
            "collector": {
                "at": NOW_TEXT,
                "run_state": "running",
                "chats": [
                    {
                        "chat_id": 1,
                        "title": "Example chat",
                        "phase": "catch_up",
                        "last_id": 99,
                        "records": 10,
                        "newest_date": NOW_TEXT,
                        "oldest_date": NOW_TEXT,
                        "paused": False,
                        "error": "no access <x>",
                        "last_contact_at": NOW_TEXT,
                        "last_recheck_at": None,
                        "backfill_kind": "none",
                        "backfill_progress": 0.5,
                        "possible_loss_since": None,
                    }
                ],
                "disk": None,
                "flood_waits": [{"chat_id": 1, "seconds": 30}],
                "warnings": ["w & w"],
                "library": [],
                "library_synced": True,
            },
            "collector_seen_at": NOW_TEXT,
            "queues": [
                {
                    "stream": "MSG",
                    "consumer": "enricher-msg",
                    "pending": 3,
                    "ack_pending": 1,
                    "redelivered": 2,
                },
                {
                    "stream": "MSG",
                    "consumer": "idle",
                    "pending": 0,
                    "ack_pending": 0,
                    "redelivered": 0,
                },
            ],
            "disk": {"path": "/data", "total_bytes": 1000, "free_bytes": 400},
            "gpu": {
                "holder": "transcriber",
                "night_window": "01:00-07:00",
                "in_night_window": True,
            },
            "last_wake": {
                "at": NOW_TEXT,
                "down_since": NOW_TEXT,
                "downtime_s": 60,
                "chats_catching_up": 2,
                "missed_jobs": [],
            },
            "failed_jobs_24h": 2,
        }
    )


def ask_response(**changes: Any) -> AskResponse:
    data: dict[str, Any] = {
        "conversation_id": "conv-1",
        "answer_id": 41,
        "answer_md": "Open an account [1] and see [2] and [9].",
        "citations": [
            {
                "n": 1,
                "chat_id": 1,
                "msg_id": 5,
                "chat_title": "Public chat",
                "date": NOW_TEXT,
                "link": "https://t.me/pub/5",
                "snippet": "s",
            },
            {
                "n": 2,
                "chat_id": 2,
                "msg_id": 6,
                "chat_title": "Private chat",
                "date": NOW_TEXT,
                "link": None,
                "snippet": "s",
            },
        ],
        "unverified_citations": ["[9]"],
        "model": "smart",
        "cached": False,
        "tool_calls": 2,
        "took_ms": 1500,
    }
    data.update(changes)
    return AskResponse.model_validate(data)


# --- bus doubles ---


def digest_event_payload(
    digest_id: int = 12, status: str = "approved", **changes: Any
) -> dict[str, Any]:
    data: dict[str, Any] = {
        "digest_id": digest_id,
        "status": status,
        "target": "@digest_channel",
        "period_from": NOW_TEXT,
        "period_to": NOW_TEXT,
    }
    data.update(changes)
    return data


def make_delivery(
    subject: str, payload: dict[str, Any], event_id: str = "evt-1", attempt: int = 1
) -> Delivery:
    body = {
        "v": 1,
        "id": event_id,
        "type": subject,
        "ts": NOW_TEXT,
        "source": "test",
        "payload": payload,
    }
    msg = SimpleNamespace(subject=subject, data=json.dumps(body).encode())
    return Delivery(msg, attempt)  # pyright: ignore[reportArgumentType]


class DedupPool:
    """The two statements of `homedeck_common.db.seen` / `first_time`, over a set."""

    def __init__(self) -> None:
        self.handled: set[tuple[str, str]] = set()
        self.read_error: Exception | None = None
        self.write_error: Exception | None = None

    async def fetchval(self, _query: str, consumer: str, event_id: str) -> int | None:
        if self.read_error is not None:
            raise self.read_error
        return 1 if (consumer, event_id) in self.handled else None

    async def execute(self, _query: str, consumer: str, event_id: str) -> str:
        if self.write_error is not None:
            raise self.write_error
        key = (consumer, event_id)
        if key in self.handled:
            return "INSERT 0 0"
        self.handled.add(key)
        return "INSERT 0 1"
