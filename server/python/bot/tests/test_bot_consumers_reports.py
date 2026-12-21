from datetime import UTC, datetime
from typing import Any, cast

import asyncpg
import pytest
from bot_helpers import DedupPool, FakeBot, make_ctx, make_delivery

from homedeck_bot import consumers, texts
from homedeck_bot.consumers import AlertHandler
from homedeck_common import subjects
from homedeck_common.api import (
    ALERT_CODE_REPORT_MORNING,
    ALERT_CODE_REPORT_WEEKLY,
    MorningReport,
    WeeklyReport,
)
from homedeck_common.bus import HandlerFatal, HandlerRetry
from homedeck_common.errors import ApiError

ALERT = subjects.Consumers.BOT_ALERT
AT = datetime(2026, 12, 21, 6, 0, 0, tzinfo=UTC)


@pytest.fixture
def pool() -> DedupPool:
    return DedupPool()


@pytest.fixture
def alerts(bot: FakeBot, redis: Any, control: Any, agent: Any, pool: DedupPool) -> AlertHandler:
    ctx = make_ctx(bot, redis, control, agent, owners=(1, 2))
    return AlertHandler(ctx, cast("asyncpg.Pool[Any]", pool))


def report_alert(code: str, **details: Any) -> dict[str, Any]:
    return {
        "level": "info",
        "code": code,
        "service": "control-api",
        "message": "Утренний отчёт готов: всё в порядке.",
        "details": details,
    }


def morning() -> MorningReport:
    return MorningReport.model_validate({"at": AT, "verdict": "fine"})


def weekly() -> WeeklyReport:
    return WeeklyReport.model_validate(
        {"at": AT, "week_from": AT, "week_to": AT, "history_days": 12, "enough_history": True}
    )


def test_the_two_report_codes_are_the_ones_the_server_raises() -> None:
    assert {"report_morning", "report_weekly"} == consumers.REPORT_CODES
    assert ALERT_CODE_REPORT_MORNING == "report_morning"
    assert ALERT_CODE_REPORT_WEEKLY == "report_weekly"


class TestAReportAlert:
    async def test_the_morning_alert_fetches_the_report_and_sends_it_to_every_owner(
        self, bot: FakeBot, alerts: AlertHandler, control: Any, pool: DedupPool
    ) -> None:
        control.morning_report.return_value = morning()
        await alerts(
            make_delivery("evt.alert.info", report_alert(ALERT_CODE_REPORT_MORNING, kind="morning"))
        )
        control.for_actor.assert_called_with("system")
        control.morning_report.assert_awaited_once_with()
        control.weekly_report.assert_not_called()
        assert sorted(str(call.chat_id) for call in bot.sent) == ["1", "2"]
        assert texts.REPORT_VERDICT_FINE in bot.texts[0]
        assert "Утренний отчёт готов" not in bot.texts[0]
        assert (ALERT, "evt-1") in pool.handled

    async def test_the_weekly_alert_fetches_the_weekly_report(
        self, bot: FakeBot, alerts: AlertHandler, control: Any
    ) -> None:
        control.weekly_report.return_value = weekly()
        await alerts(
            make_delivery("evt.alert.info", report_alert(ALERT_CODE_REPORT_WEEKLY, kind="weekly"))
        )
        control.weekly_report.assert_awaited_once_with()
        control.morning_report.assert_not_called()
        assert texts.REPORT_HISTORY.format(days=12) in bot.texts[0]

    async def test_the_kind_in_the_details_decides_when_the_code_is_a_morning_one(
        self, bot: FakeBot, alerts: AlertHandler, control: Any
    ) -> None:
        control.weekly_report.return_value = weekly()
        await alerts(
            make_delivery("evt.alert.info", report_alert(ALERT_CODE_REPORT_MORNING, kind="weekly"))
        )
        control.weekly_report.assert_awaited_once_with()

    async def test_a_report_alert_with_no_details_is_the_morning_one(
        self, bot: FakeBot, alerts: AlertHandler, control: Any
    ) -> None:
        control.morning_report.return_value = morning()
        payload = report_alert(ALERT_CODE_REPORT_MORNING)
        payload["details"] = None
        await alerts(make_delivery("evt.alert.info", payload))
        control.morning_report.assert_awaited_once_with()

    async def test_two_reports_in_a_row_are_never_collapsed(
        self, bot: FakeBot, alerts: AlertHandler, control: Any
    ) -> None:
        control.morning_report.return_value = morning()
        for event_id in ("a", "b", "c"):
            await alerts(
                make_delivery(
                    "evt.alert.info",
                    report_alert(ALERT_CODE_REPORT_MORNING, kind="morning"),
                    event_id=event_id,
                )
            )
        assert len(bot.sent) == 6
        assert all(texts.ALERT_REPEATED.split("{")[0] not in text for text in bot.texts)
        assert control.morning_report.await_count == 3

    async def test_a_redelivered_report_alert_is_not_sent_twice(
        self, bot: FakeBot, alerts: AlertHandler, control: Any
    ) -> None:
        control.morning_report.return_value = morning()
        delivery = make_delivery(
            "evt.alert.info", report_alert(ALERT_CODE_REPORT_MORNING, kind="morning")
        )
        await alerts(delivery)
        await alerts(delivery)
        assert len(bot.sent) == 2
        assert control.morning_report.await_count == 1

    async def test_an_unreachable_api_is_retried_and_nothing_is_marked_handled(
        self, bot: FakeBot, alerts: AlertHandler, control: Any, pool: DedupPool
    ) -> None:
        control.morning_report.side_effect = ApiError(503, "unavailable", "down")
        with pytest.raises(HandlerRetry):
            await alerts(make_delivery("evt.alert.info", report_alert(ALERT_CODE_REPORT_MORNING)))
        assert pool.handled == set()
        assert bot.sent == []

    async def test_an_api_refusal_is_fatal(
        self, alerts: AlertHandler, control: Any, pool: DedupPool
    ) -> None:
        control.weekly_report.side_effect = ApiError(404, "not_found", "no")
        with pytest.raises(HandlerFatal):
            await alerts(make_delivery("evt.alert.info", report_alert(ALERT_CODE_REPORT_WEEKLY)))
        assert pool.handled == set()

    async def test_a_failed_mark_does_not_undo_the_send(
        self, bot: FakeBot, alerts: AlertHandler, control: Any, pool: DedupPool
    ) -> None:
        control.morning_report.return_value = morning()
        pool.write_error = OSError("db")
        await alerts(make_delivery("evt.alert.info", report_alert(ALERT_CODE_REPORT_MORNING)))
        assert len(bot.sent) == 2

    async def test_a_database_outage_is_retried_before_anything_is_fetched(
        self, alerts: AlertHandler, control: Any, pool: DedupPool
    ) -> None:
        pool.read_error = OSError("db")
        with pytest.raises(HandlerRetry):
            await alerts(make_delivery("evt.alert.info", report_alert(ALERT_CODE_REPORT_MORNING)))
        control.morning_report.assert_not_called()


class TestTheDiskAlert:
    async def test_a_disk_alert_is_an_ordinary_alert_that_the_collapse_window_folds(
        self, bot: FakeBot, alerts: AlertHandler, control: Any
    ) -> None:
        payload = {
            "level": "warning",
            "code": "disk_low",
            "service": "control-api",
            "message": "На диске мало места",
            "details": {"subject": "/data"},
        }
        await alerts(make_delivery("evt.alert.warning", payload, event_id="a"))
        await alerts(make_delivery("evt.alert.warning", payload, event_id="b"))
        assert len(bot.sent) == 2
        control.morning_report.assert_not_called()
        assert (
            AlertHandler.collapse_key(
                __import__("homedeck_common.events", fromlist=["Alert"]).Alert.model_validate(
                    payload
                )
            )
            == "disk_low:control-api:/data"
        )
