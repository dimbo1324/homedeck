from datetime import UTC, datetime
from typing import Any

from aiogram.types import CallbackQuery, InlineKeyboardMarkup
from bot_helpers import OWNER, FakeBot, make_callback, make_message, make_user

from homedeck_bot import texts
from homedeck_bot.handlers import reports
from homedeck_bot.keyboards import ReportCb
from homedeck_common.api import MorningReport, WeeklyReport

AT = datetime(2026, 12, 21, 6, 0, 0, tzinfo=UTC)


def morning_report() -> MorningReport:
    return MorningReport.model_validate({"at": AT, "verdict": "fine"})


def weekly_report(**changes: Any) -> WeeklyReport:
    data: dict[str, Any] = {
        "at": AT,
        "week_from": AT,
        "week_to": AT,
        "history_days": 12,
        "enough_history": True,
    }
    data.update(changes)
    return WeeklyReport.model_validate(data)


def buttons(markup: InlineKeyboardMarkup | None) -> list[tuple[str, str]]:
    assert markup is not None
    return [
        (button.text, button.callback_data or "")
        for row in markup.inline_keyboard
        for button in row
    ]


async def press(bot: FakeBot, ctx: Any, action: str) -> None:
    await reports.on_report_button(make_callback(bot, "rp"), ReportCb(action=action), ctx)


class TestTheMenu:
    async def test_the_command_offers_the_four_reports(self, bot: FakeBot) -> None:
        await reports.report_command(make_message(bot, "/report"))
        assert bot.texts == [texts.REPORT_PICK]
        assert buttons(bot.sent[0].reply_markup) == [
            (texts.REPORT_MORNING_BUTTON, ReportCb(action="m").pack()),
            (texts.REPORT_WEEKLY_BUTTON, ReportCb(action="w").pack()),
            (texts.REPORT_MORNING_NOW_BUTTON, ReportCb(action="mf").pack()),
            (texts.REPORT_WEEKLY_NOW_BUTTON, ReportCb(action="wf").pack()),
        ]

    def test_a_button_fits_the_callback_limit(self) -> None:
        for action in ("m", "w", "mf", "wf"):
            assert len(ReportCb(action=action).pack().encode()) <= 64


class TestTheButtons:
    async def test_the_morning_button_shows_the_kept_report(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.morning_report.return_value = morning_report()
        await press(bot, ctx, "m")
        control.for_actor.assert_called_with(f"tg:{OWNER}")
        control.morning_report.assert_awaited_once_with(False)
        control.weekly_report.assert_not_called()
        assert bot.answers[0].text in ("", None)
        assert texts.REPORT_VERDICT_FINE in bot.texts[0]

    async def test_the_now_button_asks_for_a_fresh_one_and_says_it_is_building(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.morning_report.return_value = morning_report()
        await press(bot, ctx, "mf")
        control.morning_report.assert_awaited_once_with(True)
        assert bot.answers[0].text == texts.REPORT_BUILDING

    async def test_the_weekly_button_sends_each_part_as_its_own_message(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.weekly_report.return_value = weekly_report(
            tools={"most": [{"name": "search_messages", "count": 3}]},
            growth=[{"subject": "database", "current": 1024}],
        )
        await press(bot, ctx, "w")
        control.weekly_report.assert_awaited_once_with(False)
        control.morning_report.assert_not_called()
        assert len(bot.texts) == 3
        assert texts.REPORT_WEEKLY_TITLE.split("{")[0] in bot.texts[0]
        assert texts.REPORT_WEEK_USED in bot.texts[1]
        assert texts.REPORT_WEEK_GROWTH in bot.texts[2]

    async def test_the_weekly_now_button_is_fresh(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.weekly_report.return_value = weekly_report()
        await press(bot, ctx, "wf")
        control.weekly_report.assert_awaited_once_with(True)
        assert bot.answers[0].text == texts.REPORT_BUILDING

    async def test_an_action_nobody_offered_fetches_nothing(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        await press(bot, ctx, "x")
        assert bot.answers[0].text == texts.MENU_UNKNOWN
        assert bot.answers[0].show_alert is True
        control.morning_report.assert_not_called()
        control.weekly_report.assert_not_called()
        assert bot.sent == []

    async def test_a_button_whose_message_is_gone_is_stale(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        query = CallbackQuery(
            id="cb1", from_user=make_user(OWNER), chat_instance="ci", message=None, data="rp"
        ).as_(bot)
        await reports.on_report_button(query, ReportCb(action="m"), ctx)
        assert bot.answers[0].text == texts.STALE_BUTTON
        control.morning_report.assert_not_called()
