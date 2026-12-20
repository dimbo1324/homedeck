from typing import Any

import pytest
from aiogram.filters import CommandObject
from aiogram.fsm.context import FSMContext
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, digest_view, item, make_callback, make_message

from homedeck_bot import texts
from homedeck_bot.handlers import digests
from homedeck_bot.keyboards import DigestCb
from homedeck_bot.states import DigestEditFlow, DigestRewriteFlow
from homedeck_common.api import (
    BuildDigest,
    DigestFeedback,
    DigestModeView,
    DigestRendering,
    EditDigest,
    RewriteDigest,
)
from homedeck_common.settings import DigestMode


def command(args: str | None) -> CommandObject:
    return CommandObject(prefix="/", command="digest", args=args)


@pytest.fixture
def rendering(control: Any) -> Any:
    control.rendering.return_value = DigestRendering(parts_html=["<b>Part one</b>"])
    return control.rendering


async def press(
    bot: FakeBot, ctx: Any, state: FSMContext, action: str, digest_id: int = 12, n: int = 0
) -> None:
    query = make_callback(bot, "dg")
    await digests.on_digest_button(query, DigestCb(action=action, id=digest_id, n=n), ctx, state)


class TestBuild:
    @pytest.mark.parametrize(
        ("args", "period", "target"),
        [
            (None, None, None),
            ("", None, None),
            ("last week", "last week", None),
            ("@digest_channel", None, "@digest_channel"),
            ("last week @digest_channel", "last week", "@digest_channel"),
        ],
    )
    async def test_the_period_and_the_channel_are_split_out(
        self,
        bot: FakeBot,
        ctx: Any,
        control: Any,
        args: str | None,
        period: str | None,
        target: str | None,
    ) -> None:
        await digests.digest_command(make_message(bot), command(args), ctx)
        control.for_actor.assert_called_with("tg:1")
        control.build_digest.assert_awaited_once_with(BuildDigest(period=period, target=target))
        assert bot.texts == [texts.DIGEST_BUILD_STARTED]


class TestList:
    async def test_digests_are_listed_with_the_mode(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.digest_mode.return_value = DigestModeView(
            mode=DigestMode.MANUAL, auto_publish_after_hours=6
        )
        control.list_digests.return_value = [digest_view(digest_id=i) for i in range(15)]
        await digests.digests_command(make_message(bot), ctx)
        markup = bot.sent[0].reply_markup
        assert isinstance(markup, InlineKeyboardMarkup)
        data = [button.callback_data for row in markup.inline_keyboard for button in row]
        opened = [d for d in data if d and d.startswith("dg:open")]
        assert len(opened) == digests.LIST_LIMIT
        assert "st:mode" in data

    async def test_an_empty_list_still_answers(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        control.digest_mode.return_value = DigestModeView(
            mode=DigestMode.AUTO, auto_publish_after_hours=3
        )
        control.list_digests.return_value = []
        await digests.digests_command(make_message(bot), ctx)
        assert len(bot.sent) == 1


class TestButtons:
    async def test_open_sends_the_parts_and_the_card_for_a_draft(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, rendering: Any
    ) -> None:
        control.get_digest.return_value = digest_view(status="draft")
        await press(bot, ctx, state, "open")
        control.get_digest.assert_awaited_once_with(12)
        assert bot.texts[0] == "<b>Part one</b>"
        assert len(bot.sent) == 2
        assert bot.sent[1].reply_markup is not None

    async def test_open_shows_a_published_digest_without_buttons(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, rendering: Any
    ) -> None:
        control.get_digest.return_value = digest_view(status="published")
        await press(bot, ctx, state, "open")
        assert bot.sent[-1].reply_markup is None

    async def test_publish_only_asks_the_api_and_marks_the_message(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await press(bot, ctx, state, "publish")
        control.publish_digest.assert_awaited_once_with(12)
        assert bot.answers[0].text == texts.DIGEST_PUBLISH_REQUESTED
        assert texts.DIGEST_PUBLISH_REQUESTED in str(bot.edits[0].text)
        assert bot.edits[0].reply_markup is None

    async def test_reject(self, bot: FakeBot, ctx: Any, control: Any, state: Any) -> None:
        await press(bot, ctx, state, "reject")
        control.reject_digest.assert_awaited_once_with(12)
        assert bot.answers[0].text == texts.DIGEST_REJECTED

    async def test_removing_an_item_shows_the_updated_preview(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, rendering: Any
    ) -> None:
        control.remove_digest_item.return_value = digest_view(
            items=[item(1, removed=True), item(2)]
        )
        await press(bot, ctx, state, "rm", n=1)
        control.remove_digest_item.assert_awaited_once_with(12, 1)
        assert bot.answers[0].text == texts.DIGEST_ITEM_REMOVED.format(n=1)
        assert len(bot.sent) == 2

    @pytest.mark.parametrize("verdict", ["up", "down"])
    async def test_feedback(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, verdict: str
    ) -> None:
        await press(bot, ctx, state, verdict, n=2)
        control.digest_feedback.assert_awaited_once_with(
            12, DigestFeedback(item_no=2, verdict=verdict)
        )
        assert bot.answers[0].text == texts.DIGEST_FEEDBACK_THANKS

    async def test_edit_starts_a_dialogue_remembering_the_digest(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        await press(bot, ctx, state, "edit", digest_id=31)
        assert await state.get_state() == DigestEditFlow.text.state
        assert (await state.get_data())["digest_id"] == 31
        assert bot.texts == [texts.DIGEST_EDIT_PROMPT]

    async def test_rewrite_asks_for_wishes_and_offers_to_skip_them(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        await press(bot, ctx, state, "rewrite", digest_id=31)
        assert await state.get_state() == DigestRewriteFlow.instructions.state
        assert bot.texts == [texts.DIGEST_REWRITE_PROMPT]
        assert bot.sent[0].reply_markup is not None

    async def test_rewrite_without_wishes(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(DigestRewriteFlow.instructions)
        await press(bot, ctx, state, "rewrite0")
        control.rewrite_digest.assert_awaited_once_with(12, RewriteDigest())
        assert await state.get_state() is None
        assert bot.answers[0].text == texts.DIGEST_REWRITE_STARTED

    async def test_an_unknown_action_is_a_stale_button(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await press(bot, ctx, state, "explode")
        assert bot.answers[0].text == texts.STALE_BUTTON
        assert bot.answers[0].show_alert is True

    async def test_a_button_whose_message_is_gone_is_stale(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        query = make_callback(bot, "dg")
        gone = query.model_copy(update={"message": None})
        await digests.on_digest_button(gone, DigestCb(action="publish", id=12), ctx, state)
        control.publish_digest.assert_not_called()
        assert bot.answers[0].text == texts.STALE_BUTTON


class TestEditDialogue:
    async def test_the_new_text_replaces_the_digest_and_shows_the_preview(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, rendering: Any
    ) -> None:
        await state.set_state(DigestEditFlow.text)
        await state.update_data(digest_id=31)
        control.edit_digest.return_value = digest_view(digest_id=31)
        await digests.on_edit_text(make_message(bot, "# New text"), ctx, state)
        control.edit_digest.assert_awaited_once_with(31, EditDigest(content_md="# New text"))
        assert await state.get_state() is None
        assert bot.texts[0] == texts.DIGEST_EDITED
        assert len(bot.sent) == 3

    async def test_a_text_over_the_limit_is_refused_and_the_dialogue_stays(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(DigestEditFlow.text)
        await digests.on_edit_text(
            make_message(bot, "x" * (digests.MAX_EDIT_CHARS + 1)), ctx, state
        )
        control.edit_digest.assert_not_called()
        assert bot.texts == [texts.DIGEST_EDIT_TOO_LONG]
        assert await state.get_state() == DigestEditFlow.text.state


class TestRewriteDialogue:
    async def test_the_wishes_are_passed_on_and_clipped(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(DigestRewriteFlow.instructions)
        await state.update_data(digest_id=31)
        await digests.on_rewrite_instructions(make_message(bot, "w" * 3000), ctx, state)
        call = control.rewrite_digest.call_args
        assert call.args[0] == 31
        assert len(call.args[1].instructions) == 1000
        assert await state.get_state() is None
        assert bot.texts == [texts.DIGEST_REWRITE_STARTED]
