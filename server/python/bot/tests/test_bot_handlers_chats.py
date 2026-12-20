import json
from typing import Any, ClassVar

import pytest
from aiogram.exceptions import TelegramBadRequest
from aiogram.filters import CommandObject
from aiogram.methods import DeleteMessage
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, chat_view, make_callback, make_message, make_state

from homedeck_bot import texts
from homedeck_bot.handlers import chats, confirm
from homedeck_bot.keyboards import ChatCb, chat_key
from homedeck_bot.states import TagsFlow
from homedeck_common.api import AddChat, ChatView, RecheckRequest, UpdateChat

CHAT = chat_view()
KEY = chat_key(CHAT)


def command(name: str, args: str | None) -> CommandObject:
    return CommandObject(prefix="/", command=name, args=args)


class TestMatching:
    CHATS: ClassVar[list[ChatView]] = [
        chat_view(chat_id=1, title="Banks Uruguay", name="banks", username="bancos_uy"),
        chat_view(chat_id=2, title="Documents", name="docs", username="docs_uy"),
        chat_view(chat_id=3, title="Banks Spain", name="banks_es", username=None),
    ]

    @pytest.mark.parametrize(
        ("query", "ids"),
        [
            ("1", [1]),
            ("@bancos_uy", [1]),
            ("docs", [2]),
            ("Documents", [2]),
            ("banks", [1]),
            ("uruguay", [1]),
            ("ban", [1, 3]),
            ("zzz", []),
        ],
    )
    def test_cases(self, query: str, ids: list[int]) -> None:
        assert [chat.chat_id for chat in chats.match_chats(self.CHATS, query)] == ids

    def test_an_exact_match_wins_over_substrings(self) -> None:
        assert [c.chat_id for c in chats.match_chats(self.CHATS, "banks")] == [1]


class TestList:
    async def test_chats_are_listed_with_a_keyboard(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.list_chats.return_value = [CHAT, chat_view(chat_id=2)]
        await chats.chats_command(make_message(bot, "/chats"), ctx)
        control.for_actor.assert_called_with("tg:1")
        assert "Всего: 2" in bot.texts[0]
        assert bot.sent[0].reply_markup is not None

    async def test_an_empty_library(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        control.list_chats.return_value = []
        await chats.chats_command(make_message(bot, "/chats"), ctx)
        assert bot.texts == [texts.CHATS_EMPTY]


class TestAdd:
    async def test_usage_and_validation(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        await chats.add_command(make_message(bot), command("add", None), ctx)
        await chats.add_command(make_message(bot), command("add", "hello world"), ctx)
        assert bot.texts == [texts.ADD_USAGE, texts.ADD_BAD_REFERENCE]
        control.add_chat.assert_not_called()

    async def test_a_public_chat_is_added_and_shown(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.add_chat.return_value = CHAT
        await chats.add_command(make_message(bot), command("add", "@uy_bancos"), ctx)
        body: AddChat = control.add_chat.call_args.args[0]
        assert body.reference == "@uy_bancos"
        assert texts.ADD_DONE in bot.texts[0]
        assert "Example chat" in bot.texts[0]
        assert bot.deleted == []

    async def test_an_invitation_message_is_deleted_and_never_echoed(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.add_chat.return_value = chat_view(
            reference="https://t.me/+…", title=None, name=None
        )
        await chats.add_command(make_message(bot), command("add", "https://t.me/+AbCdEfGh123"), ctx)
        assert len(bot.of(DeleteMessage)) == 1
        assert all("AbCdEfGh123" not in text for text in bot.texts)
        assert control.add_chat.call_args.args[0].reference == "https://t.me/+AbCdEfGh123"

    async def test_a_failed_delete_does_not_stop_the_add(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        bot.fail(
            DeleteMessage,
            TelegramBadRequest(
                method=DeleteMessage(chat_id=1, message_id=1), message="cannot delete"
            ),
        )
        control.add_chat.return_value = CHAT
        await chats.add_command(make_message(bot), command("add", "t.me/+AbCd1234"), ctx)
        control.add_chat.assert_awaited_once()


class TestPauseResume:
    async def test_without_an_argument_it_is_the_whole_collector(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        await chats.pause_command(make_message(bot), command("pause", None), ctx)
        await chats.resume_command(make_message(bot), command("resume", ""), ctx)
        control.pause.assert_awaited_once_with()
        control.resume.assert_awaited_once_with()
        assert bot.texts == [texts.PAUSE_ALL, texts.RESUME_ALL]

    async def test_with_a_name_it_is_one_chat(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        control.list_chats.return_value = [
            CHAT,
            chat_view(chat_id=2, title="Other", name="other", username=None),
        ]
        await chats.pause_command(make_message(bot), command("pause", "example"), ctx)
        await chats.resume_command(make_message(bot), command("resume", "other"), ctx)
        control.pause.assert_awaited_once_with("-1001234567890")
        control.resume.assert_awaited_once_with("2")
        assert bot.texts == [texts.PAUSE_ONE, texts.RESUME_ONE]

    async def test_an_unknown_chat(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        control.list_chats.return_value = [CHAT]
        await chats.pause_command(make_message(bot), command("pause", "nothing"), ctx)
        assert bot.texts == [texts.CHAT_NOT_FOUND]
        control.pause.assert_not_called()

    async def test_an_ambiguous_chat_lists_the_candidates(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.list_chats.return_value = [
            chat_view(chat_id=1, title="Banks A", name="a", username=None),
            chat_view(chat_id=2, title="Banks B", name="b", username=None),
        ]
        await chats.pause_command(make_message(bot), command("pause", "banks"), ctx)
        assert texts.CHAT_AMBIGUOUS in bot.texts[0]
        assert "Banks A" in bot.texts[0]
        assert "Banks B" in bot.texts[0]
        control.pause.assert_not_called()


class TestTrim:
    async def test_usage(self, bot: FakeBot, ctx: Any) -> None:
        for args in (None, "0", "x", "100"):
            await chats.trim_command(make_message(bot), command("trim", args), ctx)
        assert bot.texts == [texts.TRIM_USAGE] * 4

    async def test_it_waits_for_a_confirmation_and_does_nothing_yet(
        self, bot: FakeBot, ctx: Any, control: Any, redis: Any
    ) -> None:
        await chats.trim_command(make_message(bot), command("trim", "20"), ctx)
        assert "20%" in bot.texts[0]
        assert texts.TRIM_SCOPE_ALL in bot.texts[0]
        assert texts.CONFIRM_NOTE in bot.texts[0]
        control.trim.assert_not_called()
        keys = [key async for key in redis.scan_iter("confirm:*")]
        assert len(keys) == 1
        assert json.loads(await redis.get(keys[0])) == {
            "action": confirm.TRIM,
            "user_id": 1,
            "params": {"percent": 20, "chat": None},
        }

    async def test_for_one_chat(self, bot: FakeBot, ctx: Any, control: Any, redis: Any) -> None:
        control.list_chats.return_value = [CHAT]
        await chats.trim_command(make_message(bot), command("trim", "5 example"), ctx)
        assert "в чате «Example chat»" in bot.texts[0]
        key = await anext(redis.scan_iter("confirm:*"))
        assert json.loads(await redis.get(key))["params"] == {
            "percent": 5,
            "chat": "-1001234567890",
        }

    async def test_an_unknown_chat_stops_before_asking(
        self, bot: FakeBot, ctx: Any, control: Any, redis: Any
    ) -> None:
        control.list_chats.return_value = [CHAT]
        await chats.trim_command(make_message(bot), command("trim", "5 nothing"), ctx)
        assert bot.texts == [texts.CHAT_NOT_FOUND]
        assert [k async for k in redis.scan_iter("confirm:*")] == []


class TestButtons:
    async def press(self, bot: FakeBot, ctx: Any, state: Any, **data: Any) -> Any:
        query = make_callback(bot, "ch")
        await chats.on_chat_button(query, ChatCb(**data), ctx, state)
        return query

    async def test_paging_redraws_the_list(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.list_chats.return_value = [CHAT]
        await self.press(bot, ctx, state, action="page", page=0)
        assert "Всего: 1" in str(bot.edits[0].text)
        assert bot.edits[0].reply_markup is not None

    async def test_open_shows_the_card_with_actions(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.list_chats.return_value = [CHAT]
        await self.press(bot, ctx, state, action="open", key=KEY, page=1)
        assert "<b>Example chat</b>" in str(bot.edits[0].text)
        markup = bot.edits[0].reply_markup
        assert isinstance(markup, InlineKeyboardMarkup)
        assert len(markup.inline_keyboard) == 4

    @pytest.mark.parametrize(
        ("action", "method", "toast"),
        [
            ("pause", "pause", texts.PAUSE_ONE),
            ("resume", "resume", texts.RESUME_ONE),
            ("recheck", "recheck", texts.RECHECK_STARTED),
        ],
    )
    async def test_collector_actions(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, action: str, method: str, toast: str
    ) -> None:
        control.list_chats.return_value = [CHAT]
        await self.press(bot, ctx, state, action=action, key=KEY)
        call = getattr(control, method)
        call.assert_awaited_once()
        assert call.call_args.args[0] == "-1001234567890"
        if action == "recheck":
            assert call.call_args.args[1] == RecheckRequest()
        assert bot.answers[0].text == toast
        assert bot.edits, "the card is redrawn"

    async def test_tags_starts_a_dialogue(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.list_chats.return_value = [CHAT]
        await self.press(bot, ctx, state, action="tags", key=KEY)
        assert await state.get_state() == TagsFlow.tags.state
        assert (await state.get_data())["chat_key"] == KEY
        assert bot.texts == [texts.TAGS_PROMPT]

    async def test_local_only_is_switched_on_at_once(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.list_chats.return_value = [CHAT]
        control.update_chat.return_value = chat_view(local_only=True)
        await self.press(bot, ctx, state, action="local", key=KEY)
        assert control.update_chat.call_args.args == ("-1001234567890", UpdateChat(local_only=True))
        assert bot.answers[0].text == texts.LOCAL_ON

    async def test_switching_it_off_needs_a_confirmation(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, redis: Any
    ) -> None:
        control.list_chats.return_value = [chat_view(local_only=True)]
        await self.press(bot, ctx, state, action="local", key=KEY)
        control.update_chat.assert_not_called()
        assert texts.LOCAL_OFF_ASK in bot.texts[0]
        key = await anext(redis.scan_iter("confirm:*"))
        assert json.loads(await redis.get(key))["action"] == confirm.CHAT_LOCAL_OFF

    async def test_delete_needs_a_confirmation(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, redis: Any
    ) -> None:
        control.list_chats.return_value = [CHAT]
        await self.press(bot, ctx, state, action="delete", key=KEY)
        control.delete_chat.assert_not_called()
        assert texts.DELETE_ASK in bot.texts[0]
        key = await anext(redis.scan_iter("confirm:*"))
        stored = json.loads(await redis.get(key))
        assert (stored["action"], stored["params"]) == (
            confirm.CHAT_DELETE,
            {"key": "-1001234567890"},
        )

    async def test_a_chat_that_has_gone_is_a_stale_button(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.list_chats.return_value = []
        await self.press(bot, ctx, state, action="open", key="999")
        assert bot.answers[0].text == texts.STALE_BUTTON
        assert bot.answers[0].show_alert is True

    async def test_an_unknown_action_is_stale(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.list_chats.return_value = [CHAT]
        await self.press(bot, ctx, state, action="explode", key=KEY)
        assert bot.answers[0].text == texts.STALE_BUTTON

    async def test_a_button_whose_message_is_gone_is_stale(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        query = make_callback(bot, "x").model_copy(update={"message": None})
        await chats.on_chat_button(query, ChatCb(action="open", key=KEY), ctx, state)
        assert bot.answers[0].text == texts.STALE_BUTTON
        control.list_chats.assert_not_called()


class TestTagsDialogue:
    async def test_the_tags_are_saved_and_the_dialogue_ends(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        state = make_state()
        await state.set_state(TagsFlow.tags)
        await state.update_data(chat_key=KEY)
        control.list_chats.return_value = [CHAT]
        control.update_chat.return_value = chat_view(tags=["banks", "docs"])
        await chats.on_tags(make_message(bot, "Banks, #Docs"), ctx, state)
        assert control.update_chat.call_args.args == (
            "-1001234567890",
            UpdateChat(tags=["banks", "docs"]),
        )
        assert await state.get_state() is None
        assert texts.TAGS_SAVED in bot.texts[0]

    async def test_a_dash_clears_the_tags(self, bot: FakeBot, ctx: Any, control: Any) -> None:
        state = make_state()
        await state.update_data(chat_key=KEY)
        control.list_chats.return_value = [CHAT]
        control.update_chat.return_value = CHAT
        await chats.on_tags(make_message(bot, "-"), ctx, state)
        assert control.update_chat.call_args.args[1] == UpdateChat(tags=[])

    async def test_a_vanished_chat_ends_the_dialogue(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        state = make_state()
        await state.set_state(TagsFlow.tags)
        await state.update_data(chat_key="gone")
        control.list_chats.return_value = []
        await chats.on_tags(make_message(bot, "a"), ctx, state)
        assert bot.texts == [texts.CHAT_NOT_FOUND]
        assert await state.get_state() is None
        control.update_chat.assert_not_called()
