from typing import Any

from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, make_callback, make_message

from homedeck_bot import cleanup_views, texts
from homedeck_bot.handlers import backup, cleanup
from homedeck_bot.keyboards import CLEANUP_ORDER, CleanupCb, cleanup_plan_kb, cleanup_select_kb
from homedeck_bot.observed import button_name
from homedeck_bot.states import CleanupFlow
from homedeck_common.api import (
    CLEANUP_PHRASE,
    BackupResult,
    CleanupOverview,
    CleanupPlan,
    CleanupResult,
    CleanupStepResult,
    CleanupTarget,
    CleanupTargetView,
    Consequence,
)

NOW_TEXT = "2026-12-21T12:00:00Z"
EVERYTHING = (1 << len(CLEANUP_ORDER)) - 1


def target_view(target: CleanupTarget, size: int = 2048, items: int = 3) -> CleanupTargetView:
    return CleanupTargetView(target=target, bytes=size, items=items, effect="x")


def overview(busy: bool = False) -> CleanupOverview:
    targets = [target_view(CleanupTarget(name)) for name in CLEANUP_ORDER]
    return CleanupOverview(targets=targets, busy=busy)


def plan(targets: list[CleanupTarget], needs_phrase: bool = False) -> CleanupPlan:
    return CleanupPlan.model_validate(
        {
            "token": "TOKEN0123456789ABCDEFGHJK",
            "expires_at": NOW_TEXT,
            "remove": [target_view(target).model_dump(mode="json") for target in targets],
            "keep": [],
            "consequences": [Consequence.NO_BACKUP_LEFT, Consequence.CONTAINER_LOGS_STAY],
            "needs_phrase": needs_phrase,
            "phrase": CLEANUP_PHRASE if needs_phrase else None,
        }
    )


def result(*steps: tuple[CleanupTarget, str, str | None]) -> CleanupResult:
    built = [
        CleanupStepResult(target=target, outcome=outcome, items=1, bytes=1024, reason=reason)
        for target, outcome, reason in steps
    ]
    failed = sum(step.outcome == "failed" for step in built)
    outcome = "ok" if failed == 0 else ("failed" if failed == len(built) else "partial")
    return CleanupResult(outcome=outcome, steps=built, took_s=0.2)


def data_of(markup: Any) -> list[str]:
    assert isinstance(markup, InlineKeyboardMarkup)
    return [button.callback_data or "" for row in markup.inline_keyboard for button in row]


async def press(bot: FakeBot, ctx: Any, state: Any, data: CleanupCb) -> None:
    await cleanup.on_cleanup_button(make_callback(bot, data.pack()), data, ctx, state)


class TestSelecting:
    async def test_the_command_shows_every_target_unticked(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.cleanup_overview.return_value = overview()
        await cleanup.cleanup_command(make_message(bot, "/cleanup"), ctx)
        control.for_actor.assert_called_with("tg:1")
        text = bot.texts[0]
        for name in texts.CLEANUP_TARGET_NAMES.values():
            assert name in text
        assert "☑" not in text
        assert texts.CLEANUP_BUSY not in text

    async def test_a_running_backup_is_said_on_the_screen(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.cleanup_overview.return_value = overview(busy=True)
        await cleanup.show_cleanup(make_message(bot), ctx, 1)
        assert texts.CLEANUP_BUSY in bot.texts[0]

    async def test_a_press_flips_one_box_and_keeps_the_others(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.cleanup_overview.return_value = overview()
        await press(bot, ctx, state, CleanupCb(action="tg", mask=0b00101, idx=1))
        text = bot.edits[-1].text or ""
        assert text.count("☑") == 3
        assert "cl:go:7:0:" in data_of(bot.edits[-1].reply_markup)

    async def test_flipping_a_ticked_box_unticks_it(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.cleanup_overview.return_value = overview()
        await press(bot, ctx, state, CleanupCb(action="tg", mask=0b00011, idx=0))
        assert (bot.edits[-1].text or "").count("☑") == 1

    async def test_select_all_ticks_everything(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.cleanup_overview.return_value = overview()
        await press(bot, ctx, state, CleanupCb(action="set", mask=EVERYTHING))
        assert (bot.edits[-1].text or "").count("☑") == len(CLEANUP_ORDER)

    async def test_going_on_with_nothing_ticked_is_refused_on_the_spot(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await press(bot, ctx, state, CleanupCb(action="go", mask=0))
        assert bot.answers[-1].text == texts.CLEANUP_GO_ONE
        assert bot.answers[-1].show_alert
        control.cleanup_prepare.assert_not_called()

    async def test_cancelling_removes_the_buttons_and_removes_nothing(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await press(bot, ctx, state, CleanupCb(action="no"))
        assert bot.edits[-1].text == texts.CLEANUP_CANCELLED
        control.cleanup_run.assert_not_called()


class TestConfirming:
    async def test_a_part_gets_a_plan_and_a_confirming_button_and_nothing_is_removed(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.cleanup_prepare.return_value = plan([CleanupTarget.DATABASE, CleanupTarget.BACKUPS])
        await press(bot, ctx, state, CleanupCb(action="go", mask=0b00101))
        control.cleanup_prepare.assert_awaited_once_with(
            [CleanupTarget.DATABASE, CleanupTarget.BACKUPS]
        )
        text = bot.edits[-1].text or ""
        assert texts.CLEANUP_PLAN_REMOVE in text
        assert texts.CLEANUP_CONSEQUENCES[Consequence.NO_BACKUP_LEFT] in text
        buttons = data_of(bot.edits[-1].reply_markup)
        assert buttons[0] == "cl:ok:0:0:TOKEN0123456789ABCDEFGHJK"
        control.cleanup_run.assert_not_called()
        assert await state.get_state() is None

    async def test_the_confirming_button_runs_the_plan_with_its_token_and_no_phrase(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.cleanup_run.return_value = result((CleanupTarget.LOGS, "ok", None))
        await press(bot, ctx, state, CleanupCb(action="ok", token="TOKEN"))
        control.cleanup_run.assert_awaited_once_with("TOKEN", None)
        assert bot.edits[-1].text == f"<i>{texts.CLEANUP_WORKING}</i>"
        assert texts.CLEANUP_RESULT_TITLES["ok"] in bot.texts[-1]

    async def test_a_button_without_a_token_runs_nothing(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await press(bot, ctx, state, CleanupCb(action="ok"))
        control.cleanup_run.assert_not_called()
        assert bot.answers[-1].show_alert

    async def test_everything_asks_for_the_phrase_instead_of_a_button(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.cleanup_prepare.return_value = plan(
            [CleanupTarget(name) for name in CLEANUP_ORDER], needs_phrase=True
        )
        await press(bot, ctx, state, CleanupCb(action="go", mask=EVERYTHING))
        assert CLEANUP_PHRASE in (bot.edits[-1].text or "")
        assert bot.edits[-1].reply_markup is None
        assert await state.get_state() == CleanupFlow.phrase.state
        assert (await state.get_data())["token"] == "TOKEN0123456789ABCDEFGHJK"
        control.cleanup_run.assert_not_called()


class TestPhrase:
    async def arm(self, state: Any) -> None:
        await state.set_state(CleanupFlow.phrase)
        await state.update_data(token="TOKEN")

    async def test_a_wrong_phrase_runs_nothing_and_keeps_the_dialogue(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await self.arm(state)
        await cleanup.on_phrase(make_message(bot, "да, удалить"), ctx, state)
        control.cleanup_run.assert_not_called()
        assert CLEANUP_PHRASE in bot.texts[-1]
        assert await state.get_state() == CleanupFlow.phrase.state

    async def test_the_phrase_in_any_case_runs_the_cleanup_and_ends_the_dialogue(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.cleanup_run.return_value = result(
            (CleanupTarget.DATABASE, "ok", None), (CleanupTarget.ARCHIVE, "ok", None)
        )
        await self.arm(state)
        await cleanup.on_phrase(make_message(bot, "удалить всё"), ctx, state)
        control.cleanup_run.assert_awaited_once_with("TOKEN", "удалить всё")
        assert await state.get_state() is None
        assert texts.CLEANUP_RESULT_TITLES["ok"] in bot.texts[-1]

    async def test_a_dialogue_without_its_token_starts_over(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await state.set_state(CleanupFlow.phrase)
        await cleanup.on_phrase(make_message(bot, CLEANUP_PHRASE), ctx, state)
        control.cleanup_run.assert_not_called()
        assert bot.texts[-1] == texts.CLEANUP_PHRASE_LOST
        assert await state.get_state() is None


class TestRendering:
    def test_a_failed_step_names_its_reason_in_plain_words(self) -> None:
        text = cleanup_views.result(
            result(
                (CleanupTarget.LOGS, "ok", None),
                (CleanupTarget.ARCHIVE, "failed", "collector_unavailable"),
            )
        )
        assert texts.CLEANUP_RESULT_TITLES["partial"] in text
        assert texts.CLEANUP_REASONS["collector_unavailable"] in text
        assert "collector_unavailable" not in text

    def test_an_unknown_reason_is_shown_escaped_not_lost(self) -> None:
        text = cleanup_views.result(result((CleanupTarget.LOGS, "failed", "<new>")))
        assert "&lt;new&gt;" in text

    def test_every_consequence_the_server_can_send_has_a_sentence(self) -> None:
        codes = {
            value
            for name, value in vars(Consequence).items()
            if name.isupper() and isinstance(value, str)
        }
        assert set(texts.CLEANUP_CONSEQUENCES) == codes

    def test_every_target_has_a_name_and_a_unit(self) -> None:
        for target in CleanupTarget:
            assert target.value in texts.CLEANUP_TARGET_NAMES
            assert target.value in texts.CLEANUP_TARGET_UNITS
        assert tuple(target.value for target in CleanupTarget) == CLEANUP_ORDER

    def test_every_button_fits_telegrams_limit_and_is_named_for_the_log(self) -> None:
        longest_token = "0" * 26
        for markup in (cleanup_select_kb(EVERYTHING), cleanup_plan_kb(longest_token)):
            for data in data_of(markup):
                assert len(data.encode()) <= 64, data
                assert button_name(data).startswith("cleanup.")

    def test_the_plan_text_never_shows_a_token(self) -> None:
        assert "TOKEN0123456789ABCDEFGHJK" not in cleanup_views.plan(plan([CleanupTarget.LOGS]))


class TestBackup:
    async def test_the_command_shows_the_volumes_and_their_sizes(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.backup_now.return_value = BackupResult.model_validate(
            {
                "id": "2026-12-21T03-00-00Z",
                "folder": "/data/backups/postgres/x",
                "volumes": [
                    {"number": 1, "file": "a.zip", "bytes": 3 * 1024 * 1024, "sha256": "ab"},
                    {"number": 2, "file": "b.zip", "bytes": 1024, "sha256": "cd"},
                ],
                "pieces": 4,
                "rows": 99,
                "bytes": 3 * 1024 * 1024 + 1024,
                "took_s": 12.4,
                "kept": 3,
                "logs": {"outcome": "failed", "reason": "docker proxy down"},
            }
        )
        await backup.backup_command(make_message(bot, "/backup"), ctx)
        assert bot.texts[0] == texts.BACKUP_RUNNING
        shown = bot.texts[1]
        assert "том 1" in shown
        assert "том 2" in shown
        assert "3.0 МБ" in shown
        assert "docker proxy down" in shown
        assert "/data/backups" not in shown
