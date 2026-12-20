import json
from typing import Any

import pytest
from aiogram.filters import CommandObject
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import (
    NOW_TEXT,
    FakeBot,
    make_callback,
    make_message,
    settings_view,
    status_report,
)

from homedeck_bot import texts
from homedeck_bot.handlers import search, settings, status
from homedeck_bot.keyboards import PageCb, SettingsCb
from homedeck_bot.states import SettingsFlow
from homedeck_common.api import (
    LogLines,
    MediaQueues,
    SearchHit,
    SearchPage,
    SettingsPatch,
    UsageReport,
)
from homedeck_common.settings import DigestMode


def command(name: str, args: str | None) -> CommandObject:
    return CommandObject(prefix="/", command=name, args=args)


def hit(number: int) -> SearchHit:
    return SearchHit.model_validate(
        {
            "chat_id": 1,
            "chat_title": "Public chat",
            "msg_id": number,
            "date": NOW_TEXT,
            "snippet": f"snippet number {number}",
            "link": f"https://t.me/pub/{number}",
        }
    )


def callback_data(markup: object) -> list[str | None]:
    assert isinstance(markup, InlineKeyboardMarkup)
    return [button.callback_data for row in markup.inline_keyboard for button in row]


class TestSearchCommand:
    async def test_an_empty_query_shows_the_usage(self, bot: FakeBot, ctx: Any, agent: Any) -> None:
        await search.search_command(make_message(bot), command("search", "  "), ctx)
        assert bot.texts == [texts.SEARCH_USAGE]
        agent.search_messages.assert_not_called()

    async def test_the_query_and_the_period_go_to_the_agent_with_duplicates_hidden(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        agent.search_messages.return_value = SearchPage(hits=[hit(1)])
        await search.search_command(
            make_message(bot), command("search", "bank fees | last week"), ctx
        )
        agent.for_actor.assert_called_with("tg:1")
        agent.search_messages.assert_awaited_once_with(
            {"query": "bank fees", "limit": 50, "hide_duplicates": True, "period": "last week"}
        )

    async def test_no_period_means_no_period_argument(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        agent.search_messages.return_value = SearchPage(hits=[hit(1)])
        await search.search_command(make_message(bot), command("search", "bank fees"), ctx)
        assert "period" not in agent.search_messages.call_args.args[0]

    async def test_nothing_found(self, bot: FakeBot, ctx: Any, agent: Any, redis: Any) -> None:
        agent.search_messages.return_value = SearchPage(hits=[])
        await search.search_command(make_message(bot), command("search", "zzz"), ctx)
        assert bot.texts == [texts.SEARCH_EMPTY]
        assert [key async for key in redis.scan_iter("bot:search:*")] == []

    async def test_one_page_has_no_pager(self, bot: FakeBot, ctx: Any, agent: Any) -> None:
        agent.search_messages.return_value = SearchPage(hits=[hit(n) for n in range(1, 4)])
        await search.search_command(make_message(bot), command("search", "x"), ctx)
        assert "snippet number 3" in bot.texts[0]
        assert bot.sent[0].reply_markup is None

    async def test_many_hits_are_stored_and_shown_ten_to_a_page(
        self, bot: FakeBot, ctx: Any, agent: Any, redis: Any
    ) -> None:
        agent.search_messages.return_value = SearchPage(hits=[hit(n) for n in range(1, 26)])
        await search.search_command(make_message(bot), command("search", "x"), ctx)
        assert "snippet number 10" in bot.texts[0]
        assert "snippet number 11" not in bot.texts[0]
        assert "Найдено: 25" in bot.texts[0]
        keys = [key async for key in redis.scan_iter("bot:search:*")]
        assert len(keys) == 1
        assert len(json.loads(await redis.get(keys[0]))) == 25
        assert any(d and d.startswith("sp:") for d in callback_data(bot.sent[0].reply_markup))


class TestSearchPaging:
    async def stored(self, ctx: Any, count: int) -> str:
        return await ctx.search_pages.put(
            [hit(n).model_dump(mode="json", by_alias=True) for n in range(1, count + 1)]
        )

    async def test_the_next_page_replaces_the_message(self, bot: FakeBot, ctx: Any) -> None:
        token = await self.stored(ctx, 25)
        await search.search_page(make_callback(bot, "sp"), PageCb(token=token, page=1), ctx)
        assert "snippet number 11" in str(bot.edits[0].text)
        assert "snippet number 10" not in str(bot.edits[0].text)
        assert bot.edits[0].reply_markup is not None

    @pytest.mark.parametrize(("asked", "first"), [(99, 21), (-4, 1)])
    async def test_a_page_out_of_range_is_clamped(
        self, bot: FakeBot, ctx: Any, asked: int, first: int
    ) -> None:
        token = await self.stored(ctx, 25)
        await search.search_page(make_callback(bot, "sp"), PageCb(token=token, page=asked), ctx)
        assert f"snippet number {first}" in str(bot.edits[0].text)

    async def test_expired_results_are_said_so(self, bot: FakeBot, ctx: Any) -> None:
        await search.search_page(make_callback(bot, "sp"), PageCb(token="gone", page=0), ctx)
        assert bot.answers[0].text == texts.SEARCH_EXPIRED
        assert bot.answers[0].show_alert is True
        assert bot.edits == []


class TestSettings:
    async def press(self, bot: FakeBot, ctx: Any, state: Any, action: str) -> None:
        await settings.on_settings_button(
            make_callback(bot, "st"), SettingsCb(action=action), ctx, state
        )

    async def test_the_settings_are_shown_with_buttons(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.settings.return_value = settings_view()
        await settings.settings_command(make_message(bot), ctx)
        assert texts.SETTINGS_TITLE in bot.texts[0]
        assert "st:mode" in callback_data(bot.sent[0].reply_markup)

    async def test_switching_from_auto_to_manual_is_immediate(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.settings.return_value = settings_view(mode=DigestMode.AUTO, hours=4)
        await self.press(bot, ctx, state, "mode")
        control.set_digest_mode.assert_awaited_once_with(DigestMode.MANUAL, 4)
        assert bot.texts == [texts.DIGEST_MODE_SET.format(mode="manual")]

    async def test_switching_to_auto_waits_for_a_confirmation(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, redis: Any
    ) -> None:
        control.settings.return_value = settings_view(mode=DigestMode.MANUAL, hours=4)
        await self.press(bot, ctx, state, "mode")
        control.set_digest_mode.assert_not_called()
        assert texts.CONFIRM_NOTE in bot.texts[0]
        assert len([key async for key in redis.scan_iter("confirm:*")]) == 1

    @pytest.mark.parametrize(
        ("action", "start", "expected"),
        [("hours_up", 6, 7), ("hours_down", 6, 5), ("hours_down", 1, 1), ("hours_up", 72, 72)],
    )
    async def test_the_hours_step_within_bounds(
        self,
        bot: FakeBot,
        ctx: Any,
        control: Any,
        state: Any,
        action: str,
        start: int,
        expected: int,
    ) -> None:
        control.settings.return_value = settings_view(hours=start)
        control.patch_settings.return_value = settings_view(hours=expected)
        await self.press(bot, ctx, state, action)
        control.patch_settings.assert_awaited_once_with(
            SettingsPatch(auto_publish_after_hours=expected)
        )
        assert bot.answers[0].text == texts.SETTINGS_SAVED
        assert bot.edits[0].reply_markup is not None

    @pytest.mark.parametrize(
        ("action", "start", "expected"),
        [
            ("thr_up", 0.45, 0.5),
            ("thr_down", 0.45, 0.4),
            ("thr_up", 1.0, 1.0),
            ("thr_down", 0.0, 0.0),
        ],
    )
    async def test_the_threshold_steps_by_five_hundredths_within_zero_and_one(
        self,
        bot: FakeBot,
        ctx: Any,
        control: Any,
        state: Any,
        action: str,
        start: float,
        expected: float,
    ) -> None:
        control.settings.return_value = settings_view(threshold=start)
        control.patch_settings.return_value = settings_view(threshold=expected)
        await self.press(bot, ctx, state, action)
        control.patch_settings.assert_awaited_once_with(SettingsPatch(relevance_threshold=expected))

    async def test_the_target_button_starts_a_dialogue(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.settings.return_value = settings_view()
        await self.press(bot, ctx, state, "target")
        assert await state.get_state() == SettingsFlow.target.state
        assert bot.texts == [texts.SETTINGS_TARGET_PROMPT]

    async def test_an_unknown_button_is_stale_and_changes_nothing(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.settings.return_value = settings_view()
        await self.press(bot, ctx, state, "bogus")
        control.patch_settings.assert_not_called()
        assert bot.answers[0].text == texts.STALE_BUTTON

    async def test_a_valid_channel_is_saved(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(SettingsFlow.target)
        control.patch_settings.return_value = settings_view()
        await settings.on_target(make_message(bot, " @news_channel "), ctx, state)
        control.patch_settings.assert_awaited_once_with(
            SettingsPatch(default_target="@news_channel")
        )
        assert await state.get_state() is None
        assert bot.texts[0] == texts.SETTINGS_SAVED

    @pytest.mark.parametrize("text", ["news", "@", "two words", "https://t.me/x"])
    async def test_a_bad_channel_keeps_the_dialogue_open(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, text: str
    ) -> None:
        await state.set_state(SettingsFlow.target)
        await settings.on_target(make_message(bot, text), ctx, state)
        control.patch_settings.assert_not_called()
        assert bot.texts == [texts.SETTINGS_TARGET_BAD]
        assert await state.get_state() == SettingsFlow.target.state

    async def test_a_numeric_channel_id_is_accepted(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.patch_settings.return_value = settings_view()
        await settings.on_target(make_message(bot, "-1001234567890"), ctx, state)
        assert control.patch_settings.call_args.args[0].default_target == "-1001234567890"


class TestStatusCommands:
    async def test_status(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        control.status.return_value = status_report()
        await status.status(make_message(bot), ctx)
        assert texts.STATUS_TITLE in bot.texts[0]
        assert "bot" in bot.texts[0]

    async def test_media(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        control.media_queues.return_value = MediaQueues()
        await status.media(make_message(bot), ctx)
        assert texts.MEDIA_TITLE in bot.texts[0]

    async def test_usage_asks_for_a_day_and_a_week(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        report = UsageReport.model_validate({"from": NOW_TEXT, "to": NOW_TEXT, "rows": []})
        control.usage.return_value = report
        await status.usage(make_message(bot), ctx)
        assert [call.args for call in control.usage.call_args_list] == [("day",), ("week",)]
        assert texts.USAGE_TITLE in bot.texts[0]


class TestLogs:
    async def test_without_a_service_it_shows_the_usage(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        await status.logs(make_message(bot), command("logs", None), ctx)
        await status.logs(make_message(bot), command("logs", "Bad;Name"), ctx)
        assert bot.texts == [texts.LOGS_USAGE] * 2
        control.logs.assert_not_called()

    @pytest.mark.parametrize(
        ("args", "count"),
        [("bot", 30), ("bot 5", 5), ("bot 9999", 200), ("bot 0", 1), ("bot many", 30)],
    )
    async def test_the_line_count_is_bounded(
        self, bot: FakeBot, ctx: Any, control: Any, args: str, count: int
    ) -> None:
        control.logs.return_value = LogLines(service="bot", lines=["one"])
        await status.logs(make_message(bot), command("logs", args), ctx)
        control.logs.assert_awaited_once_with("bot", count)

    async def test_lines_are_escaped_and_clipped_inside_a_pre_block(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.logs.return_value = LogLines(
            service="bot", lines=["<script>alert(1)</script>", "y" * 1000]
        )
        await status.logs(make_message(bot), command("logs", "bot"), ctx)
        text = bot.texts[0]
        assert "<script>" not in text
        assert "&lt;script&gt;" in text
        assert text.startswith("<b>bot</b>\n<pre>")
        assert "y" * 401 not in text

    async def test_no_lines(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        control.logs.return_value = LogLines(service="bot", lines=[])
        await status.logs(make_message(bot), command("logs", "bot"), ctx)
        assert bot.texts == [texts.LOGS_EMPTY]
