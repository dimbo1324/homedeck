from typing import Any

import pytest
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, chat_view, make_callback, make_message

from homedeck_bot import texts
from homedeck_bot.handlers import confirm
from homedeck_bot.keyboards import ConfirmCb, chat_key
from homedeck_common.api import DigestModeView, UpdateChat
from homedeck_common.settings import DigestMode

CHAT = chat_view(local_only=True)


async def press(bot: FakeBot, ctx: Any, token: str, yes: bool, user_id: int = 1) -> None:
    query = make_callback(bot, "cf", user_id=user_id)
    await confirm.on_confirm(query, ConfirmCb(token=token, yes=yes), ctx)


class TestAsking:
    async def test_the_question_carries_a_button_pair_and_nothing_is_executed(
        self, bot: FakeBot, ctx: Any, control: Any, redis: Any
    ) -> None:
        await confirm.ask_confirmation(ctx, make_message(bot), 1, confirm.LOGOUT, {}, "Log out?")
        assert "Log out?" in bot.texts[0]
        assert texts.CONFIRM_NOTE in bot.texts[0]
        markup = bot.sent[0].reply_markup
        assert isinstance(markup, InlineKeyboardMarkup)
        row = markup.inline_keyboard[0]
        assert [button.text for button in row] == [texts.CONFIRM_YES, texts.CONFIRM_NO]
        control.logout.assert_not_called()
        assert len([key async for key in redis.scan_iter("confirm:*")]) == 1


class TestPressing:
    @pytest.mark.parametrize(
        ("action", "params", "done"),
        [
            (confirm.CHAT_DELETE, {"key": "docs"}, texts.DELETE_DONE),
            (confirm.TRIM, {"percent": 20, "chat": None}, texts.TRIM_DONE),
            (confirm.TRIM, {"percent": 5, "chat": "-100"}, texts.TRIM_DONE),
            (confirm.LOGOUT, {}, texts.LOGOUT_DONE),
        ],
    )
    async def test_yes_runs_the_action_with_confirm_true(
        self,
        bot: FakeBot,
        ctx: Any,
        control: Any,
        action: str,
        params: dict[str, Any],
        done: str,
    ) -> None:
        token = await ctx.confirmations.create(1, action, params)
        await press(bot, ctx, token, yes=True)
        control.for_actor.assert_called_with("tg:1")
        calls = {
            confirm.CHAT_DELETE: control.delete_chat,
            confirm.TRIM: control.trim,
            confirm.LOGOUT: control.logout,
        }[action]
        calls.assert_awaited_once()
        assert calls.call_args.kwargs == {"confirm": True}
        assert bot.edits[-1].text == done
        assert [answer.text for answer in bot.answers] == [texts.WORKING]

    async def test_trim_passes_the_percent_and_the_chat(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        token = await ctx.confirmations.create(1, confirm.TRIM, {"percent": 5, "chat": "-100"})
        await press(bot, ctx, token, yes=True)
        assert control.trim.call_args.args == (5, "-100")

    async def test_dropping_local_only_updates_the_chat_that_the_key_names(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.list_chats.return_value = [CHAT]
        token = await ctx.confirmations.create(1, confirm.CHAT_LOCAL_OFF, {"key": chat_key(CHAT)})
        await press(bot, ctx, token, yes=True)
        assert control.update_chat.call_args.args == (
            "-1001234567890",
            UpdateChat(local_only=False),
        )
        assert bot.edits[-1].text == texts.LOCAL_OFF_DONE

    async def test_dropping_local_only_for_a_vanished_chat_changes_nothing(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.list_chats.return_value = []
        token = await ctx.confirmations.create(1, confirm.CHAT_LOCAL_OFF, {"key": "999"})
        await press(bot, ctx, token, yes=True)
        control.update_chat.assert_not_called()
        assert bot.edits[-1].text == texts.CHAT_NOT_FOUND

    async def test_auto_mode_keeps_the_current_hours_and_sends_the_confirm_flag(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.digest_mode.return_value = DigestModeView(
            mode=DigestMode.MANUAL, auto_publish_after_hours=9
        )
        token = await ctx.confirmations.create(1, confirm.DIGEST_AUTO, {})
        await press(bot, ctx, token, yes=True)
        control.set_digest_mode.assert_awaited_once_with(DigestMode.AUTO, 9, confirm=True)
        assert "auto" in str(bot.edits[-1].text)

    async def test_no_cancels_and_executes_nothing(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        token = await ctx.confirmations.create(1, confirm.LOGOUT, {})
        await press(bot, ctx, token, yes=False)
        control.logout.assert_not_called()
        assert bot.edits[-1].text == texts.CONFIRM_CANCELLED

    async def test_a_button_works_once(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        token = await ctx.confirmations.create(1, confirm.LOGOUT, {})
        await press(bot, ctx, token, yes=True)
        await press(bot, ctx, token, yes=True)
        control.logout.assert_awaited_once()
        assert bot.answers[-1].show_alert is True
        assert texts.CONFIRM_EXPIRED in str(bot.edits[-1].text)

    async def test_an_unknown_token_is_expired(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        await press(bot, ctx, "nothing", yes=True)
        assert bot.answers[0].text == texts.CONFIRM_EXPIRED
        control.logout.assert_not_called()

    async def test_someone_elses_button_does_nothing_and_stays_valid(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        token = await ctx.confirmations.create(1, confirm.LOGOUT, {})
        await press(bot, ctx, token, yes=True, user_id=2)
        control.logout.assert_not_called()
        assert bot.answers[0].text == texts.CONFIRM_EXPIRED
        await press(bot, ctx, token, yes=True, user_id=1)
        control.logout.assert_awaited_once()

    async def test_an_action_nobody_knows_is_an_internal_error(
        self, bot: FakeBot, ctx: Any
    ) -> None:
        token = await ctx.confirmations.create(1, "format_disk", {})
        await press(bot, ctx, token, yes=True)
        assert bot.answers[0].text == texts.INTERNAL_ERROR
        assert bot.edits == []


def test_every_confirmable_action_has_an_executor() -> None:
    assert set(confirm.EXECUTORS) == {
        confirm.CHAT_DELETE,
        confirm.CHAT_LOCAL_OFF,
        confirm.TRIM,
        confirm.LOGOUT,
        confirm.DIGEST_AUTO,
    }
