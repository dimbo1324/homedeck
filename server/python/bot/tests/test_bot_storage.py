# pyright: basic, reportPrivateImportUsage=false
"""`/storage`: the parts, the plan of a switch and its confirmation."""

from typing import Any

from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, make_callback, make_message

from homedeck_bot import storage_views, texts
from homedeck_bot.handlers import storage
from homedeck_bot.keyboards import StorageCb, storage_pick_kb, storage_plan_kb
from homedeck_bot.observed import button_name
from homedeck_common.api import StorageOverview, StorageSwitchPlan, StorageSwitchResult

TOKEN = "TOKEN0123456789ABCDEFGHJK"


def part(number: int, **fields: Any) -> dict[str, Any]:
    base: dict[str, Any] = {
        "number": number,
        "host_path": f"E:/part-{number}",
        "attached": True,
        "online": True,
        "active_for": [],
        "chats": 3,
        "messages": 120,
        "bytes": 4096,
    }
    base.update(fields)
    return base


def overview(*parts: dict[str, Any], busy: bool = False) -> StorageOverview:
    return StorageOverview.model_validate(
        {"installation": "inst", "parts": list(parts), "busy": busy}
    )


def plan() -> StorageSwitchPlan:
    return StorageSwitchPlan.model_validate(
        {
            "token": TOKEN,
            "expires_at": "2026-12-21T12:10:00Z",
            "number": 2,
            "kinds": ["archive", "backups"],
            "consequences": ["collection_pauses_for_a_minute", "something_new"],
        }
    )


def result(outcome: str = "ok", reason: str | None = None) -> StorageSwitchResult:
    step = {
        "kind": "archive",
        "outcome": "ok" if outcome == "ok" else "failed",
        "reason": reason,
        "chats": 2,
        "files": 4,
        "bytes": 2048,
    }
    return StorageSwitchResult.model_validate(
        {"outcome": outcome, "number": 2, "steps": [step], "took_s": 1.0}
    )


def data_of(markup: Any) -> list[str]:
    assert isinstance(markup, InlineKeyboardMarkup)
    return [button.callback_data or "" for row in markup.inline_keyboard for button in row]


async def press(bot: FakeBot, ctx: Any, data: StorageCb) -> None:
    await storage.on_storage_button(make_callback(bot, data.pack()), data, ctx)


class TestScreen:
    async def test_the_command_shows_each_part_and_where_it_writes(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.storage_overview.return_value = overview(
            part(1, active_for=["archive", "backups"]), part(2)
        )
        await storage.storage_command(make_message(bot, "/storage"), ctx)
        text = bot.texts[0]
        assert "Часть 1" in text
        assert "Часть 2" in text
        assert "архив переписок" in text
        assert texts.STORAGE_SEALED in text

    async def test_only_a_part_that_is_online_gets_a_button(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.storage_overview.return_value = overview(
            part(1), part(2), part(3, online=False), part(4, attached=False, online=False)
        )
        await storage.show_storage(make_message(bot), ctx, 1)
        buttons = data_of(bot.sent[-1].reply_markup)
        assert buttons == [
            StorageCb(action="pick", number=1).pack(),
            StorageCb(action="pick", number=2).pack(),
        ]

    async def test_a_part_that_is_away_is_said_with_what_waits(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.storage_overview.return_value = overview(part(1), part(2, online=False))
        await storage.show_storage(make_message(bot), ctx, 1)
        assert texts.STORAGE_AWAY in bot.texts[0]
        assert texts.STORAGE_AWAY_NOTE.format(parts="2") in bot.texts[0]

    async def test_a_running_job_is_said(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        control.storage_overview.return_value = overview(part(1), busy=True)
        await storage.show_storage(make_message(bot), ctx, 1)
        assert texts.STORAGE_BUSY in bot.texts[0]


class TestSwitching:
    async def test_a_pick_shows_the_plan_with_a_confirm_button(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.storage_prepare.return_value = plan()
        await press(bot, ctx, StorageCb(action="pick", number=2))
        control.storage_prepare.assert_awaited_once_with(2)
        text = bot.edits[-1].text or ""
        assert texts.STORAGE_CONSEQUENCES["collection_pauses_for_a_minute"] in text
        assert "something_new" in text
        assert data_of(bot.edits[-1].reply_markup) == [
            StorageCb(action="ok", token=TOKEN).pack(),
            StorageCb(action="no").pack(),
        ]

    async def test_a_confirmation_runs_the_switch_and_says_what_it_did(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.storage_run.return_value = result()
        await press(bot, ctx, StorageCb(action="ok", token=TOKEN))
        control.storage_run.assert_awaited_once_with(TOKEN)
        assert "Теперь пишем в часть 2" in bot.texts[-1]
        assert "2 чатов" in bot.texts[-1]

    async def test_a_failed_step_names_its_reason_in_words(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.storage_run.return_value = result("failed", "part_offline")
        await press(bot, ctx, StorageCb(action="ok", token=TOKEN))
        assert texts.STORAGE_REASONS["part_offline"] in bot.texts[-1]

    async def test_cancelling_changes_nothing(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        await press(bot, ctx, StorageCb(action="no"))
        assert bot.edits[-1].text == texts.STORAGE_CANCELLED
        control.storage_run.assert_not_called()

    async def test_a_button_without_a_token_or_a_part_is_stale(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        await press(bot, ctx, StorageCb(action="ok"))
        await press(bot, ctx, StorageCb(action="pick"))
        assert bot.answers[-1].show_alert
        control.storage_run.assert_not_called()
        control.storage_prepare.assert_not_called()


class TestTimeout:
    async def test_a_timed_out_archive_is_said_with_the_steps_not_run(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.storage_run.return_value = StorageSwitchResult.model_validate(
            {
                "outcome": "failed",
                "number": 2,
                "took_s": 900.0,
                "collector_may_finish": True,
                "steps": [
                    {"kind": "archive", "outcome": "failed", "reason": "timeout"},
                    {"kind": "backups", "outcome": "not_run", "reason": "archive_may_still_finish"},
                ],
            }
        )
        await press(bot, ctx, StorageCb(action="ok", token=TOKEN))
        text = bot.texts[-1]
        assert texts.STORAGE_MAY_FINISH in text
        assert "не выполнялось" in text


class TestTexts:
    def test_the_buttons_fit_the_limit_and_are_observed_by_name(self) -> None:
        for data in (
            StorageCb(action="pick", number=99).pack(),
            StorageCb(action="ok", token=TOKEN).pack(),
        ):
            assert len(data.encode()) <= 64
        assert button_name(StorageCb(action="pick", number=2).pack()) == "storage.pick"
        assert storage_pick_kb([]).inline_keyboard == []
        assert len(storage_plan_kb(TOKEN).inline_keyboard) == 2

    def test_every_reason_the_server_gives_has_words(self) -> None:
        for code in ("part_offline", "foreign_part", "part_in_use", "timeout", "switch_failed"):
            assert code in texts.STORAGE_REASONS

    def test_a_host_folder_with_markup_is_escaped(self) -> None:
        value = overview(part(2, host_path="E:/<b>x</b>"))
        assert "<b>x</b>" not in storage_views.overview(value)
