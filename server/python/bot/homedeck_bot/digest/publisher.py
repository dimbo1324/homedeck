"""Publishing an approved digest to its channel with the Bot API (spec §6.11 steps 8-9).

Idempotent by construction: the digest's status is read first (a published one is left alone),
progress is saved in Valkey after every message so a redelivered event resumes instead of
posting twice, and a lock keeps two deliveries from publishing at once. In `auto` mode an
approved digest carries `publish_at`; it waits in a Valkey sorted set until then.
"""

import asyncio
import json
import re
import time
from dataclasses import dataclass, field
from enum import StrEnum
from typing import Any, Final, cast

from aiogram import Bot
from aiogram.exceptions import (
    TelegramBadRequest,
    TelegramForbiddenError,
    TelegramNetworkError,
    TelegramRetryAfter,
    TelegramServerError,
)
from redis.asyncio import Redis

from homedeck_bot import texts
from homedeck_bot.digest.telegraph import TelegraphClient, TelegraphError
from homedeck_bot.fmt import esc, esc_attr
from homedeck_bot.replies import send_html
from homedeck_common.api import DigestPublished, DigestRendering
from homedeck_common.clients import ControlApiClient
from homedeck_common.errors import ApiError
from homedeck_common.events import DigestStatus
from homedeck_common.logging import get_logger, note, process, skipped
from homedeck_common.shutdown import sleep_or_stop

log = get_logger(__name__)

SCHEDULE_KEY: Final = "bot:digest:scheduled"
PROGRESS_TTL: Final = 7 * 24 * 3600
LOCK_TTL: Final = 300
SCHEDULER_TICK: Final = 30.0
TEASER_ITEMS: Final = 12
_ITEM_TITLE = re.compile(r"<b>(\d+\. .+?)</b>")


class PublishOutcome(StrEnum):
    PUBLISHED = "published"
    ALREADY_PUBLISHED = "already_published"
    NOT_APPROVED = "not_approved"


class PublishRetry(Exception):  # noqa: N818
    """A transient failure: Telegram or the control API is not ready; try again later."""

    log_outcome = "retry"

    def __init__(self, reason: str, delay: float | None = None) -> None:
        super().__init__(reason)
        self.delay = delay


class PublishFatal(Exception):  # noqa: N818
    """The digest cannot be published as it stands (the bot is not the channel's admin, the
    channel does not exist, the digest vanished)."""

    log_outcome = "failed"


@dataclass(slots=True)
class Progress:
    mode: str
    telegraph_url: str | None = None
    message_ids: list[int] = field(default_factory=list[int])

    def dump(self) -> str:
        return json.dumps({"mode": self.mode, "url": self.telegraph_url, "ids": self.message_ids})

    @classmethod
    def load(cls, raw: str | None) -> "Progress | None":
        if not raw:
            return None
        try:
            data: dict[str, Any] = json.loads(raw)
            return cls(str(data["mode"]), data.get("url"), [int(i) for i in data.get("ids", [])])
        except (ValueError, KeyError, TypeError):
            return None


def _as_text(value: bytes | str | None) -> str | None:
    return value.decode() if isinstance(value, bytes) else value


def parse_target(target: str) -> int | str:
    stripped = target.strip()
    return int(stripped) if re.fullmatch(r"-?\d+", stripped) else stripped


def build_teaser(parts: list[str], telegraph_url: str) -> str:
    """A short first post: the digest's heading, its item titles and the Telegraph link."""
    lines = parts[0].split("\n")
    heading = "\n".join(lines[:2]) if lines and lines[0].startswith("<b>") else ""
    titles = [match.group(1) for part in parts for match in _ITEM_TITLE.finditer(part)]
    body = "\n".join(f"• {title}" for title in titles[:TEASER_ITEMS])
    link = f'<a href="{esc_attr(telegraph_url)}">{texts.TELEGRAPH_LINK}</a>'
    return "\n\n".join(piece for piece in (heading, body, link) if piece)


class DigestPublisher:
    def __init__(
        self,
        bot: Bot,
        control: ControlApiClient,
        redis: Redis,
        telegraph: TelegraphClient,
        owners: tuple[int, ...],
    ) -> None:
        self._bot = bot
        self._control = control.for_actor("system")
        self._redis = redis
        self._telegraph = telegraph
        self._owners = owners

    async def publish(self, digest_id: int) -> PublishOutcome:
        lock = f"bot:digest:lock:{digest_id}"
        if not await self._redis.set(lock, "1", nx=True, ex=LOCK_TTL):
            raise PublishRetry("another delivery is publishing this digest", 30.0)
        try:
            return await self._publish_locked(digest_id)
        finally:
            await self._redis.delete(lock)

    async def _publish_locked(self, digest_id: int) -> PublishOutcome:
        async with process("bot.digest_publish", digest_id=digest_id):
            outcome = await self._publish_steps(digest_id)
            note("result", outcome.value)
            if outcome is not PublishOutcome.PUBLISHED:
                skipped()
            return outcome

    async def _publish_steps(self, digest_id: int) -> PublishOutcome:
        view = await self._control.get_digest(digest_id)
        if view.status is DigestStatus.PUBLISHED:
            return PublishOutcome.ALREADY_PUBLISHED
        if view.status is not DigestStatus.APPROVED:
            note("status", view.status.value)
            return PublishOutcome.NOT_APPROVED
        rendering = await self._control.rendering(digest_id)
        if not rendering.parts_html:
            raise PublishFatal("the digest has no text to publish")
        target = parse_target(view.target)
        key = f"bot:digest:progress:{digest_id}"
        progress = Progress.load(_as_text(await self._redis.get(key)))
        if progress is None:
            progress = await self._plan(rendering)
            await self._redis.set(key, progress.dump(), ex=PROGRESS_TTL)
        parts = rendering.parts_html
        if progress.mode == "telegraph" and progress.telegraph_url:
            if not progress.message_ids:
                teaser = build_teaser(parts, progress.telegraph_url)
                await self._post(target, teaser, progress, key, preview=True)
        else:
            for index in range(len(progress.message_ids), len(parts)):
                await self._post(target, parts[index], progress, key)
        await self._control.mark_published(
            digest_id,
            DigestPublished(message_ids=progress.message_ids, telegraph_url=progress.telegraph_url),
        )
        await self._redis.delete(key)
        await self._redis.zrem(SCHEDULE_KEY, str(digest_id))
        note("parts", len(progress.message_ids))
        note("mode", progress.mode)
        return PublishOutcome.PUBLISHED

    async def _plan(self, rendering: DigestRendering) -> Progress:
        if len(rendering.parts_html) > 1 and rendering.telegraph_nodes is not None:
            try:
                url = await self._telegraph.create_page(
                    rendering.telegraph_title or "Дайджест", rendering.telegraph_nodes
                )
            except TelegraphError as error:
                log.warning("Telegraph unavailable; posting the parts instead", reason=error.code)
            else:
                return Progress(mode="telegraph", telegraph_url=url)
        return Progress(mode="parts")

    async def _post(
        self, target: int | str, text: str, progress: Progress, key: str, preview: bool = False
    ) -> None:
        try:
            sent = await send_html(self._bot, target, text, preview=preview)
        except TelegramRetryAfter as error:
            raise PublishRetry("Telegram asked to slow down", float(error.retry_after)) from error
        except (TelegramNetworkError, TelegramServerError) as error:
            raise PublishRetry(f"Telegram unreachable ({type(error).__name__})") from error
        except (TelegramForbiddenError, TelegramBadRequest) as error:
            raise PublishFatal(
                "бот не может писать в канал: проверьте, что он администратор с правом публикации"
            ) from error
        progress.message_ids.extend(message.message_id for message in sent)
        await self._redis.set(key, progress.dump(), ex=PROGRESS_TTL)

    async def schedule(self, digest_id: int, publish_at: float) -> None:
        await self._redis.zadd(SCHEDULE_KEY, {str(digest_id): publish_at})

    async def _notify_failure(self, digest_id: int, reason: str) -> None:
        text = texts.DIGEST_PUBLISH_FAILED.format(id=digest_id, target="канал", reason=esc(reason))
        for owner in self._owners:
            try:
                await send_html(self._bot, owner, text)
            except (TelegramForbiddenError, TelegramBadRequest, TelegramNetworkError) as error:
                log.warning("could not tell an owner", error_type=type(error).__name__)

    async def notify_failure(self, digest_id: int, reason: str) -> None:
        await self._notify_failure(digest_id, reason)

    async def run_scheduler(self, stop: asyncio.Event) -> None:
        """Publishes digests whose `publish_at` has come, unless they were rejected meanwhile."""
        while not stop.is_set():
            due: Any = await self._redis.zrangebyscore(  # pyright: ignore[reportUnknownMemberType]
                SCHEDULE_KEY, 0, time.time()
            )
            for member in cast("list[bytes | str]", due):
                raw = _as_text(member) or ""
                digest_id = int(raw)
                try:
                    await self.publish(digest_id)
                except PublishRetry as error:
                    log.warning(
                        "scheduled publication will be retried",
                        digest_id=digest_id,
                        reason=str(error),
                    )
                    continue
                except PublishFatal as error:
                    await self._redis.zrem(SCHEDULE_KEY, raw)
                    await self.notify_failure(digest_id, str(error))
                    continue
                except ApiError as error:
                    log.warning(
                        "scheduled publication hit an API error",
                        digest_id=digest_id,
                        reason=error.code,
                    )
                    if error.code == "not_found":
                        await self._redis.zrem(SCHEDULE_KEY, raw)
                    continue
                await self._redis.zrem(SCHEDULE_KEY, raw)
            if await sleep_or_stop(stop, SCHEDULER_TICK):
                return
