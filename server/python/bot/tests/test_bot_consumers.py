from datetime import timedelta
from typing import Any, cast

import asyncpg
import pytest
from aiogram.exceptions import (
    TelegramBadRequest,
    TelegramForbiddenError,
    TelegramNetworkError,
    TelegramRetryAfter,
    TelegramServerError,
)
from aiogram.methods import SendMessage
from bot_helpers import (
    NOW,
    DedupPool,
    FakeBot,
    digest_event_payload,
    digest_view,
    make_ctx,
    make_delivery,
)

from homedeck_bot import consumers, texts
from homedeck_bot.consumers import AlertHandler, DigestHandler
from homedeck_bot.digest.publisher import (
    SCHEDULE_KEY,
    DigestPublisher,
    PublishFatal,
    PublishOutcome,
    PublishRetry,
)
from homedeck_common import subjects
from homedeck_common.api import DigestRendering
from homedeck_common.bus import HandlerFatal, HandlerRetry
from homedeck_common.errors import ApiError
from homedeck_common.events import AlertLevel

DIGEST = subjects.Consumers.BOT_DIGEST
ALERT = subjects.Consumers.BOT_ALERT
SEND = SendMessage(chat_id=1, text="x")


class FakePublisher:
    def __init__(self) -> None:
        self.published: list[int] = []
        self.scheduled: list[tuple[int, float]] = []
        self.failures: list[tuple[int, str]] = []
        self.error: Exception | None = None

    async def publish(self, digest_id: int) -> PublishOutcome:
        if self.error is not None:
            raise self.error
        self.published.append(digest_id)
        return PublishOutcome.PUBLISHED

    async def schedule(self, digest_id: int, publish_at: float) -> None:
        self.scheduled.append((digest_id, publish_at))

    async def notify_failure(self, digest_id: int, reason: str) -> None:
        self.failures.append((digest_id, reason))


@pytest.fixture
def pool() -> DedupPool:
    return DedupPool()


@pytest.fixture
def publisher() -> FakePublisher:
    return FakePublisher()


@pytest.fixture
def handler(
    bot: FakeBot, redis: Any, control: Any, agent: Any, pool: DedupPool, publisher: FakePublisher
) -> DigestHandler:
    ctx = make_ctx(bot, redis, control, agent, owners=(1, 2))
    return DigestHandler(ctx, cast("DigestPublisher", publisher), cast("asyncpg.Pool[Any]", pool))


@pytest.fixture
def alerts(bot: FakeBot, redis: Any, control: Any, agent: Any, pool: DedupPool) -> AlertHandler:
    ctx = make_ctx(bot, redis, control, agent, owners=(1, 2))
    return AlertHandler(ctx, cast("asyncpg.Pool[Any]", pool))


class TestApiFailure:
    @pytest.mark.parametrize("code", sorted(consumers.TRANSIENT_API))
    def test_what_may_pass_is_retried(self, code: str) -> None:
        assert isinstance(consumers.api_failure(ApiError(503, code, "m")), HandlerRetry)

    @pytest.mark.parametrize("code", ["not_found", "invalid", "confirmation_required"])
    def test_what_never_will_is_fatal(self, code: str) -> None:
        assert isinstance(consumers.api_failure(ApiError(404, code, "m")), HandlerFatal)


class TestToOwners:
    async def deliver(
        self, bot: FakeBot, owners: tuple[int, ...], errors: dict[int, Exception]
    ) -> None:
        async def send(owner: int) -> None:
            if owner in errors:
                raise errors[owner]

        await consumers.to_owners(bot, owners, send)

    async def test_every_owner_gets_the_message(self, bot: FakeBot) -> None:
        seen: list[int] = []

        async def send(owner: int) -> None:
            seen.append(owner)

        await consumers.to_owners(bot, (1, 2), send)
        assert seen == [1, 2]

    async def test_an_owner_who_blocked_the_bot_is_skipped(self, bot: FakeBot) -> None:
        await self.deliver(bot, (1, 2), {1: TelegramForbiddenError(SEND, "blocked")})

    async def test_a_refused_message_is_not_retried(self, bot: FakeBot) -> None:
        await self.deliver(bot, (1,), {1: TelegramBadRequest(SEND, "chat not found")})

    async def test_a_transient_failure_for_everyone_is_retried(self, bot: FakeBot) -> None:
        with pytest.raises(HandlerRetry):
            await self.deliver(
                bot,
                (1, 2),
                {1: TelegramNetworkError(SEND, "down"), 2: TelegramServerError(SEND, "boom")},
            )

    async def test_a_flood_wait_is_transient(self, bot: FakeBot) -> None:
        with pytest.raises(HandlerRetry):
            await self.deliver(bot, (1,), {1: TelegramRetryAfter(SEND, "slow", 5)})

    async def test_one_delivery_is_enough_not_to_retry(self, bot: FakeBot) -> None:
        await self.deliver(bot, (1, 2), {1: TelegramNetworkError(SEND, "down")})

    async def test_a_forbidden_owner_alone_is_not_retried(self, bot: FakeBot) -> None:
        await self.deliver(bot, (1,), {1: TelegramForbiddenError(SEND, "blocked")})


class TestDraft:
    async def test_the_preview_goes_to_every_owner(
        self, bot: FakeBot, handler: DigestHandler, control: Any, pool: DedupPool
    ) -> None:
        control.get_digest.return_value = digest_view(status="draft")
        control.rendering.return_value = DigestRendering(parts_html=["<b>Part</b>"])
        await handler(make_delivery(subjects.DIGEST_DRAFT, digest_event_payload(status="draft")))
        control.for_actor.assert_called_with("system")
        assert sorted(str(call.chat_id) for call in bot.sent) == ["1", "1", "2", "2"]
        assert (DIGEST, "evt-1") in pool.handled

    async def test_a_redelivered_event_does_nothing(
        self, bot: FakeBot, handler: DigestHandler, control: Any, pool: DedupPool
    ) -> None:
        pool.handled.add((DIGEST, "evt-1"))
        await handler(make_delivery(subjects.DIGEST_DRAFT, digest_event_payload(status="draft")))
        control.get_digest.assert_not_called()
        assert bot.calls == []

    async def test_an_api_outage_is_retried_and_the_event_is_not_marked(
        self, handler: DigestHandler, control: Any, pool: DedupPool
    ) -> None:
        control.get_digest.side_effect = ApiError(503, "unavailable", "down")
        with pytest.raises(HandlerRetry):
            await handler(
                make_delivery(subjects.DIGEST_DRAFT, digest_event_payload(status="draft"))
            )
        assert pool.handled == set()

    async def test_a_vanished_digest_is_fatal(
        self, handler: DigestHandler, control: Any, pool: DedupPool
    ) -> None:
        control.get_digest.side_effect = ApiError(404, "not_found", "gone")
        with pytest.raises(HandlerFatal):
            await handler(
                make_delivery(subjects.DIGEST_DRAFT, digest_event_payload(status="draft"))
            )
        assert pool.handled == set()

    async def test_a_database_outage_when_checking_is_retried(
        self, handler: DigestHandler, control: Any, pool: DedupPool
    ) -> None:
        pool.read_error = OSError("db")
        with pytest.raises(HandlerRetry):
            await handler(
                make_delivery(subjects.DIGEST_DRAFT, digest_event_payload(status="draft"))
            )
        control.get_digest.assert_not_called()

    async def test_a_failed_mark_does_not_undo_the_work(
        self, bot: FakeBot, handler: DigestHandler, control: Any, pool: DedupPool
    ) -> None:
        control.get_digest.return_value = digest_view(status="draft")
        control.rendering.return_value = DigestRendering(parts_html=["<b>Part</b>"])
        pool.write_error = OSError("db")
        await handler(make_delivery(subjects.DIGEST_DRAFT, digest_event_payload(status="draft")))
        assert bot.sent

    async def test_a_payload_that_does_not_parse_is_fatal(self, handler: DigestHandler) -> None:
        with pytest.raises(HandlerFatal):
            await handler(make_delivery(subjects.DIGEST_DRAFT, {"digest_id": "x"}))


class TestApproved:
    async def test_an_approved_digest_is_published_at_once(
        self, handler: DigestHandler, publisher: FakePublisher, pool: DedupPool
    ) -> None:
        await handler(make_delivery(subjects.DIGEST_APPROVED, digest_event_payload()))
        assert publisher.published == [12]
        assert (DIGEST, "evt-1") in pool.handled

    async def test_a_redelivered_approval_never_publishes_twice(
        self, handler: DigestHandler, publisher: FakePublisher
    ) -> None:
        delivery = make_delivery(subjects.DIGEST_APPROVED, digest_event_payload())
        await handler(delivery)
        await handler(delivery)
        assert publisher.published == [12]

    async def test_a_distant_publish_time_schedules_instead(
        self, bot: FakeBot, handler: DigestHandler, publisher: FakePublisher
    ) -> None:
        later = (
            (NOW.__class__.now(NOW.tzinfo) + timedelta(hours=3)).isoformat().replace("+00:00", "Z")
        )
        await handler(
            make_delivery(subjects.DIGEST_APPROVED, digest_event_payload(publish_at=later))
        )
        assert publisher.published == []
        assert [digest_id for digest_id, _ in publisher.scheduled] == [12]
        assert texts.DIGEST_AUTO_NOTICE.split("{")[0] in bot.texts[0]

    async def test_a_publish_time_in_the_past_publishes_now(
        self, handler: DigestHandler, publisher: FakePublisher
    ) -> None:
        await handler(
            make_delivery(
                subjects.DIGEST_APPROVED,
                digest_event_payload(publish_at="2020-01-01T00:00:00Z"),
            )
        )
        assert publisher.published == [12]
        assert publisher.scheduled == []

    async def test_a_transient_publishing_failure_is_retried_and_not_marked(
        self, handler: DigestHandler, publisher: FakePublisher, pool: DedupPool
    ) -> None:
        publisher.error = PublishRetry("telegram is down")
        with pytest.raises(HandlerRetry):
            await handler(make_delivery(subjects.DIGEST_APPROVED, digest_event_payload()))
        assert pool.handled == set()

    async def test_a_hopeless_publishing_failure_tells_the_owners_and_is_fatal(
        self, handler: DigestHandler, publisher: FakePublisher
    ) -> None:
        publisher.error = PublishFatal("not an admin")
        with pytest.raises(HandlerFatal):
            await handler(make_delivery(subjects.DIGEST_APPROVED, digest_event_payload()))
        assert publisher.failures == [(12, "not an admin")]


class TestNotices:
    async def test_published(self, bot: FakeBot, handler: DigestHandler) -> None:
        await handler(
            make_delivery(subjects.DIGEST_PUBLISHED, digest_event_payload(status="published"))
        )
        assert sorted(str(call.chat_id) for call in bot.sent) == ["1", "2"]
        assert "12" in bot.texts[0]
        assert "@digest_channel" in bot.texts[0]

    async def test_rejected(self, bot: FakeBot, handler: DigestHandler) -> None:
        await handler(
            make_delivery(subjects.DIGEST_REJECTED, digest_event_payload(status="rejected"))
        )
        assert bot.texts == [texts.DIGEST_REJECTED_NOTICE.format(id=12)] * 2

    async def test_an_unexpected_subject_is_fatal(self, handler: DigestHandler) -> None:
        with pytest.raises(HandlerFatal):
            await handler(make_delivery("digest.surprise", digest_event_payload()))


def alert_payload(**changes: Any) -> dict[str, Any]:
    data: dict[str, Any] = {
        "level": "warning",
        "code": "disk_high",
        "service": "collector",
        "message": "disk <90%> full",
    }
    data.update(changes)
    return data


class TestAlerts:
    def test_the_collapse_key_names_the_code_the_service_and_the_qualifier(self) -> None:
        from homedeck_common.events import Alert

        plain = Alert(level=AlertLevel.INFO, code="c", service="s", message="m")
        with_chat = Alert(
            level=AlertLevel.INFO, code="c", service="s", message="m", details={"chat_id": 5}
        )
        with_service = Alert(
            level=AlertLevel.INFO, code="c", service="s", message="m", details={"service": "x"}
        )
        listing = Alert(level=AlertLevel.INFO, code="c", service="s", message="m", details=[1])
        assert AlertHandler.collapse_key(plain) == "c:s:"
        assert AlertHandler.collapse_key(with_chat) == "c:s:5"
        assert AlertHandler.collapse_key(with_service) == "c:s:x"
        assert AlertHandler.collapse_key(listing) == "c:s:"

    async def test_two_deletions_of_history_are_two_messages(
        self, bot: FakeBot, alerts: AlertHandler
    ) -> None:
        for event_id, freed in (("a", 12), ("b", 3)):
            message = f"freed {freed} GB: deleted 1 parts"
            payload = alert_payload(code="disk_freed", message=message)
            await alerts(make_delivery("evt.alert.warning", payload, event_id=event_id))
        assert len(bot.sent) == 4

    async def test_an_alert_reaches_every_owner_escaped(
        self, bot: FakeBot, alerts: AlertHandler, pool: DedupPool
    ) -> None:
        await alerts(make_delivery("evt.alert.warning", alert_payload()))
        assert sorted(str(call.chat_id) for call in bot.sent) == ["1", "2"]
        assert "&lt;90%&gt;" in bot.texts[0]
        assert (ALERT, "evt-1") in pool.handled

    async def test_a_redelivered_alert_is_not_sent_again(
        self, bot: FakeBot, alerts: AlertHandler
    ) -> None:
        delivery = make_delivery("evt.alert.warning", alert_payload())
        await alerts(delivery)
        await alerts(delivery)
        assert len(bot.sent) == 2

    async def test_repeats_within_the_window_are_folded_into_the_next_message(
        self, bot: FakeBot, alerts: AlertHandler, redis: Any
    ) -> None:
        await alerts(make_delivery("evt.alert.warning", alert_payload(), event_id="a"))
        await alerts(make_delivery("evt.alert.warning", alert_payload(), event_id="b"))
        await alerts(make_delivery("evt.alert.warning", alert_payload(), event_id="c"))
        assert len(bot.sent) == 2
        key = AlertHandler.collapse_key(
            __import__("homedeck_common.events", fromlist=["Alert"]).Alert.model_validate(
                alert_payload()
            )
        )
        await redis.delete(f"bot:alert:{key}")
        await alerts(make_delivery("evt.alert.warning", alert_payload(), event_id="d"))
        assert len(bot.sent) == 4
        assert texts.ALERT_REPEATED.format(count=2) in bot.texts[-1]

    async def test_a_failed_delivery_is_retried_and_not_swallowed_by_the_window(
        self, bot: FakeBot, alerts: AlertHandler, pool: DedupPool
    ) -> None:
        bot.fail(SendMessage, TelegramNetworkError(SEND, "down"))
        bot.fail(SendMessage, TelegramNetworkError(SEND, "down"))
        delivery = make_delivery("evt.alert.warning", alert_payload())
        with pytest.raises(HandlerRetry):
            await alerts(delivery)
        assert pool.handled == set()
        await alerts(delivery)
        assert len(bot.sent) == 4
        assert (ALERT, "evt-1") in pool.handled

    async def test_a_database_outage_is_retried(
        self, alerts: AlertHandler, pool: DedupPool
    ) -> None:
        pool.read_error = OSError("db")
        with pytest.raises(HandlerRetry):
            await alerts(make_delivery("evt.alert.warning", alert_payload()))

    async def test_a_failed_mark_does_not_undo_the_send(
        self, bot: FakeBot, alerts: AlertHandler, pool: DedupPool
    ) -> None:
        pool.write_error = OSError("db")
        await alerts(make_delivery("evt.alert.warning", alert_payload()))
        assert len(bot.sent) == 2


def test_the_specs_name_the_right_streams() -> None:
    assert consumers.DIGEST_SPEC.durable == DIGEST
    assert consumers.ALERT_SPEC.durable == ALERT
    assert subjects.DIGEST_APPROVED in consumers.DIGEST_SPEC.filter_subjects
    assert SCHEDULE_KEY.startswith("bot:")
