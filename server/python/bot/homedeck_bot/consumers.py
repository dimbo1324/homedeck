"""The bot's two durable consumers: `bot-digest` (digest.draft / approved / published /
rejected) and `bot-alert` (evt.alert.*). Both follow the bus rules: ack only after the work,
`HandlerRetry` for what may succeed later, `HandlerFatal` for what never will."""

import time
from collections.abc import Awaitable, Callable
from typing import Any, Final

import asyncpg
from aiogram import Bot
from aiogram.exceptions import (
    TelegramBadRequest,
    TelegramForbiddenError,
    TelegramNetworkError,
    TelegramRetryAfter,
    TelegramServerError,
)

from homedeck_bot import report_views, texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.digest.preview import send_preview
from homedeck_bot.digest.publisher import DigestPublisher, PublishFatal, PublishRetry
from homedeck_bot.fmt import esc, fmt_dt
from homedeck_bot.replies import send_html
from homedeck_common import db, subjects
from homedeck_common.api import ALERT_CODE_REPORT_MORNING, ALERT_CODE_REPORT_WEEKLY
from homedeck_common.bus import ConsumerSpec, Delivery, HandlerFatal, HandlerRetry
from homedeck_common.errors import ApiError
from homedeck_common.events import Alert, DigestEvent
from homedeck_common.logging import get_logger, process

log = get_logger(__name__)

TRANSIENT_API: Final = frozenset(
    {"unavailable", "timeout", "upstream", "internal", "collector_unavailable"}
)
_TRANSIENT_TELEGRAM = (TelegramRetryAfter, TelegramNetworkError, TelegramServerError)
AUTO_GRACE_S: Final = 5.0

DIGEST_SPEC: Final = ConsumerSpec.new(
    subjects.STREAM_DIGEST.name,
    subjects.Consumers.BOT_DIGEST,
    subjects.DIGEST_DRAFT,
    subjects.DIGEST_APPROVED,
    subjects.DIGEST_PUBLISHED,
    subjects.DIGEST_REJECTED,
).with_concurrency(2)
ALERT_SPEC: Final = ConsumerSpec.new(
    subjects.STREAM_ALERT.name, subjects.Consumers.BOT_ALERT, *subjects.STREAM_ALERT.subjects
).with_concurrency(4)


def api_failure(error: ApiError) -> HandlerRetry | HandlerFatal:
    if error.code in TRANSIENT_API:
        return HandlerRetry(f"control API: {error.code}")
    return HandlerFatal(f"control API: {error.code}")


async def to_owners(
    bot: Bot, owners: tuple[int, ...], send: Callable[[int], Awaitable[Any]]
) -> None:
    """Runs `send` for every owner. An owner who blocked the bot is skipped; the message is
    retried only if nobody got it and a transient error was the reason."""
    delivered = 0
    transient = 0
    for owner in owners:
        try:
            await send(owner)
            delivered += 1
        except TelegramForbiddenError:
            log.warning("an owner has blocked the bot", owner=owner)
        except _TRANSIENT_TELEGRAM as error:
            transient += 1
            log.warning("owner delivery failed", error_type=type(error).__name__)
        except TelegramBadRequest as error:
            log.warning("Telegram refused a message", error_type=type(error).__name__)
    if delivered == 0 and transient:
        raise HandlerRetry("Telegram is not reachable")


class DigestHandler:
    def __init__(
        self, ctx: BotContext, publisher: DigestPublisher, pool: "asyncpg.Pool[Any]"
    ) -> None:
        self._ctx = ctx
        self._publisher = publisher
        self._pool = pool

    async def __call__(self, delivery: Delivery) -> None:
        envelope = delivery.envelope(DigestEvent)
        consumer = subjects.Consumers.BOT_DIGEST
        try:
            if await db.seen(self._pool, consumer, envelope.id):
                return
        except (asyncpg.PostgresError, OSError) as error:
            raise HandlerRetry(f"database: {type(error).__name__}") from error
        try:
            async with process("bot.event", level="debug", subject=delivery.subject):
                await self._dispatch(delivery.subject, envelope.payload)
        except ApiError as error:
            raise api_failure(error) from error
        try:
            await db.first_time(self._pool, consumer, envelope.id)
        except (asyncpg.PostgresError, OSError) as error:
            log.warning("could not mark an event handled", error_type=type(error).__name__)

    async def _dispatch(self, subject: str, event: DigestEvent) -> None:
        if subject == subjects.DIGEST_DRAFT:
            await self._on_draft(event)
        elif subject == subjects.DIGEST_APPROVED:
            await self._on_approved(event)
        elif subject == subjects.DIGEST_PUBLISHED:
            text = texts.DIGEST_PUBLISHED_NOTICE.format(
                id=event.digest_id, target=esc(event.target)
            )
            await self._tell_owners(text)
        elif subject == subjects.DIGEST_REJECTED:
            await self._tell_owners(texts.DIGEST_REJECTED_NOTICE.format(id=event.digest_id))
        else:
            raise HandlerFatal(f"unexpected subject {subject}")

    async def _tell_owners(self, text: str) -> None:
        ctx = self._ctx
        await to_owners(ctx.bot, ctx.owners, lambda owner: send_html(ctx.bot, owner, text))

    async def _on_draft(self, event: DigestEvent) -> None:
        ctx = self._ctx
        control = ctx.control.for_actor("system")
        view = await control.get_digest(event.digest_id)
        await to_owners(
            ctx.bot,
            ctx.owners,
            lambda owner: send_preview(ctx.bot, control, owner, view, ctx.tz),
        )

    async def _on_approved(self, event: DigestEvent) -> None:
        publish_at = event.publish_at
        if publish_at is not None and publish_at.timestamp() > time.time() + AUTO_GRACE_S:
            await self._publisher.schedule(event.digest_id, publish_at.timestamp())
            text = texts.DIGEST_AUTO_NOTICE.format(
                id=event.digest_id, when=fmt_dt(publish_at, self._ctx.tz), target=esc(event.target)
            )
            await self._tell_owners(text)
            return
        try:
            await self._publisher.publish(event.digest_id)
        except PublishRetry as error:
            raise HandlerRetry(str(error)) from error
        except PublishFatal as error:
            await self._publisher.notify_failure(event.digest_id, str(error))
            raise HandlerFatal(str(error)) from error


REPORT_CODES: Final = frozenset({ALERT_CODE_REPORT_MORNING, ALERT_CODE_REPORT_WEEKLY})


class AlertHandler:
    def __init__(self, ctx: BotContext, pool: "asyncpg.Pool[Any]") -> None:
        self._ctx = ctx
        self._pool = pool

    @staticmethod
    def collapse_key(alert: Alert) -> str:
        if alert.code == views.ALERT_CODE_DISK_FREED:
            # Each one is history lost: only a repeat with the same figures is folded.
            return f"{alert.code}:{alert.service}:{alert.message}"
        details = alert.details if isinstance(alert.details, dict) else {}
        qualifier = details.get("service") or details.get("chat_id") or details.get("subject") or ""
        return f"{alert.code}:{alert.service}:{qualifier}"

    async def __call__(self, delivery: Delivery) -> None:
        envelope = delivery.envelope(Alert)
        consumer = subjects.Consumers.BOT_ALERT
        try:
            if await db.seen(self._pool, consumer, envelope.id):
                return
        except (asyncpg.PostgresError, OSError) as error:
            raise HandlerRetry(f"database: {type(error).__name__}") from error
        ctx = self._ctx
        if envelope.payload.code in REPORT_CODES:
            await self._deliver_report(envelope.payload)
            try:
                await db.first_time(self._pool, consumer, envelope.id)
            except (asyncpg.PostgresError, OSError) as error:
                log.warning("could not mark an alert handled", error_type=type(error).__name__)
            return
        key = self.collapse_key(envelope.payload)
        send, repeats = await ctx.alerts.admit(key)
        if send:
            text = views.alert(envelope.payload, repeats)
            try:
                async with process("bot.event", level="debug", subject=delivery.subject):
                    await to_owners(
                        ctx.bot, ctx.owners, lambda owner: send_html(ctx.bot, owner, text)
                    )
            except HandlerRetry:
                await ctx.alerts.release(key)
                raise
        try:
            await db.first_time(self._pool, consumer, envelope.id)
        except (asyncpg.PostgresError, OSError) as error:
            log.warning("could not mark an alert handled", error_type=type(error).__name__)

    async def _deliver_report(self, alert: Alert) -> None:
        """A scheduled report: the alert only names it, the report is fetched from the API and
        sent whole. Never collapsed: each one is its own day's."""
        ctx = self._ctx
        details = alert.details if isinstance(alert.details, dict) else {}
        weekly = alert.code == ALERT_CODE_REPORT_WEEKLY or details.get("kind") == "weekly"
        control = ctx.control.for_actor("system")
        try:
            if weekly:
                parts = report_views.weekly(await control.weekly_report(), ctx.tz)
            else:
                parts = [report_views.morning(await control.morning_report(), ctx.tz)]
        except ApiError as error:
            raise api_failure(error) from error
        async with process("bot.event", level="debug", report="weekly" if weekly else "morning"):
            for part in parts:
                await to_owners(
                    ctx.bot, ctx.owners, lambda owner, text=part: send_html(ctx.bot, owner, text)
                )
