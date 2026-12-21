import json
from typing import Any

import pytest
from aiogram.exceptions import TelegramBadRequest
from aiogram.filters import CommandObject
from aiogram.methods import EditMessageReplyMarkup, SendMessage
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, ask_response, make_callback, make_message

from homedeck_bot import texts
from homedeck_bot.handlers import ask
from homedeck_bot.keyboards import AskCb, RateCb, answer_kb, with_rating
from homedeck_common.api import AskRequest, HotItem, RateAction, RateResponse, Rating
from homedeck_common.errors import ApiError


def command(name: str, args: str | None) -> CommandObject:
    return CommandObject(prefix="/", command=name, args=args)


def hot_item() -> HotItem:
    return HotItem.model_validate(
        {
            "item_type": "topic",
            "item_id": "t1",
            "title": "Bank fees",
            "score": 2.5,
            "messages": 12,
            "authors": 4,
            "chats": ["Example chat"],
            "z_trend": 1.5,
            "sample_links": ["https://t.me/pub/5"],
        }
    )


class TestAskCommand:
    async def test_without_a_question_it_explains_the_usage(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        await ask.ask_command(make_message(bot), command("ask", "   "), ctx)
        assert bot.texts == [texts.ASK_USAGE]
        agent.ask.assert_not_called()

    async def test_a_question_starts_a_new_conversation_and_renders_the_answer(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        await ctx.conversations.set(1, "old")
        agent.ask.return_value = ask_response()
        await ask.ask_command(make_message(bot), command("ask", "how to open an account"), ctx)
        request: AskRequest = agent.ask.call_args.args[0]
        assert request.question == "how to open an account"
        assert request.conversation_id is None
        assert request.fresh is False
        agent.for_actor.assert_called_with("tg:1")
        assert "Open an account" in bot.texts[0]
        assert "https://t.me/pub/5" in bot.texts[0]
        markup = bot.sent[0].reply_markup
        assert isinstance(markup, InlineKeyboardMarkup)
        assert [[b.callback_data for b in row] for row in markup.inline_keyboard] == [
            ["rt:up:41", "rt:down:41"]
        ]
        assert await ctx.conversations.get(1) == "conv-1"

    async def test_a_very_long_question_is_cut(self, bot: FakeBot, ctx: Any, agent: Any) -> None:
        agent.ask.return_value = ask_response()
        await ask.ask_command(make_message(bot), command("ask", "q" * 9000), ctx)
        assert len(agent.ask.call_args.args[0].question) == ask.MAX_QUESTION_CHARS

    async def test_a_cached_answer_offers_a_fresh_one(
        self, bot: FakeBot, ctx: Any, agent: Any, redis: Any
    ) -> None:
        agent.ask.return_value = ask_response(cached=True)
        await ask.ask_command(make_message(bot), command("ask", "again"), ctx)
        markup = bot.sent[0].reply_markup
        assert isinstance(markup, InlineKeyboardMarkup)
        assert markup.inline_keyboard[0][0].callback_data == "rt:up:41"
        data = markup.inline_keyboard[1][0].callback_data
        assert data is not None
        assert data.startswith("aq:")
        token = AskCb.unpack(data).token
        assert json.loads(await redis.get(f"bot:ask:{token}")) == {"q": "again"}


class TestPlainText:
    async def test_a_plain_message_continues_the_conversation(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        await ctx.conversations.set(1, "conv-7")
        agent.ask.return_value = ask_response(conversation_id="conv-7")
        await ask.plain_text(make_message(bot, "and fees?"), ctx)
        request: AskRequest = agent.ask.call_args.args[0]
        assert request.question == "and fees?"
        assert request.conversation_id == "conv-7"


class TestAskAgain:
    async def test_the_button_asks_again_without_the_cache(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        await ctx.conversations.set(1, "conv-7")
        token = await ctx.questions.put({"q": "fees?"})
        agent.ask.return_value = ask_response(conversation_id="conv-7")
        await ask.ask_again(make_callback(bot, "aq"), AskCb(token=token), ctx)
        request: AskRequest = agent.ask.call_args.args[0]
        assert (request.question, request.fresh, request.conversation_id) == (
            "fees?",
            True,
            "conv-7",
        )
        assert bot.answers[0].text == texts.WORKING
        assert len(bot.sent) == 1

    async def test_an_expired_question_is_said_so(self, bot: FakeBot, ctx: Any, agent: Any) -> None:
        await ask.ask_again(make_callback(bot, "aq"), AskCb(token="gone"), ctx)
        assert bot.answers[0].text == texts.ASK_REFRESH_EXPIRED
        assert bot.answers[0].show_alert is True
        agent.ask.assert_not_called()

    async def test_a_stored_value_of_the_wrong_shape_is_treated_as_expired(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        token = await ctx.questions.put(["not", "a", "dict"])
        await ask.ask_again(make_callback(bot, "aq"), AskCb(token=token), ctx)
        assert bot.answers[0].text == texts.ASK_REFRESH_EXPIRED
        agent.ask.assert_not_called()


def rated_message(bot: FakeBot, rating: Rating | None = None, cached: bool = False) -> Any:
    markup = answer_kb(41, "tok" if cached else None)
    if rating is not None:
        markup = with_rating(markup, 41, rating)
    return make_message(bot, "an answer").model_copy(update={"reply_markup": markup})


class TestRating:
    @pytest.mark.parametrize(
        ("pressed", "result", "toast", "marked"),
        [
            ("up", Rating.UP, texts.RATE_SET_UP, ["👍 ✓", "👎"]),
            ("down", Rating.DOWN, texts.RATE_SET_DOWN, ["👍", "👎 ✓"]),
            ("down", None, texts.RATE_WITHDRAWN, ["👍", "👎"]),
        ],
    )
    async def test_a_thumb_is_sent_to_the_agent_and_shown_marked(
        self,
        bot: FakeBot,
        ctx: Any,
        agent: Any,
        pressed: str,
        result: Rating | None,
        toast: str,
        marked: list[str],
    ) -> None:
        agent.rate_answer.return_value = RateResponse(answer_id=41, rating=result)
        callback = make_callback(bot, "rt", message=rated_message(bot, cached=True))
        await ask.rate_answer(callback, RateCb(action=pressed, id=41), ctx)
        agent.rate_answer.assert_awaited_once_with(41, RateAction(pressed))
        assert bot.answers[0].text == toast
        edit = bot.of(EditMessageReplyMarkup)[0]
        rows = edit.reply_markup.inline_keyboard
        assert [button.text for button in rows[0]] == marked
        assert rows[1][0].callback_data == "aq:tok"

    async def test_a_button_of_an_unknown_kind_is_refused_without_calling_the_agent(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        await ask.rate_answer(make_callback(bot, "rt"), RateCb(action="sideways", id=41), ctx)
        assert bot.answers[0].text == texts.RATE_UNKNOWN
        assert bot.answers[0].show_alert is True
        agent.rate_answer.assert_not_called()

    async def test_an_answer_that_is_gone_is_said_so(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        agent.rate_answer.side_effect = ApiError(404, "not_found", "there is no such answer")
        await ask.rate_answer(make_callback(bot, "rt"), RateCb(action="up", id=41), ctx)
        assert bot.answers[0].text == texts.RATE_GONE
        assert bot.of(EditMessageReplyMarkup) == []

    async def test_another_api_failure_is_not_swallowed(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        agent.rate_answer.side_effect = ApiError(503, "upstream", "down")
        with pytest.raises(ApiError):
            await ask.rate_answer(make_callback(bot, "rt"), RateCb(action="up", id=41), ctx)

    async def test_an_unchanged_keyboard_is_not_an_error(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        agent.rate_answer.return_value = RateResponse(answer_id=41, rating=Rating.UP)
        bot.fail(
            EditMessageReplyMarkup,
            TelegramBadRequest(
                method=SendMessage(chat_id=1, text="x"),
                message="Bad Request: message is not modified",
            ),
        )
        callback = make_callback(bot, "rt", message=rated_message(bot, Rating.UP))
        await ask.rate_answer(callback, RateCb(action="up", id=41), ctx)
        assert bot.answers[0].text == texts.RATE_SET_UP


class TestHot:
    async def test_the_default_period_is_a_week(self, bot: FakeBot, ctx: Any, agent: Any) -> None:
        agent.hot_topics.return_value = [hot_item()]
        await ask.hot_command(make_message(bot), command("hot", None), ctx)
        agent.hot_topics.assert_awaited_once_with({"period": "last week", "k": 10})
        assert "Bank fees" in bot.texts[0]

    async def test_a_named_period(self, bot: FakeBot, ctx: Any, agent: Any) -> None:
        agent.hot_topics.return_value = []
        await ask.hot_command(make_message(bot), command("hot", " Day "), ctx)
        agent.hot_topics.assert_awaited_once_with({"period": "last day", "k": 10})
        assert bot.texts == [texts.HOT_EMPTY]

    async def test_an_unknown_period_shows_the_usage(
        self, bot: FakeBot, ctx: Any, agent: Any
    ) -> None:
        await ask.hot_command(make_message(bot), command("hot", "year"), ctx)
        assert bot.texts == [texts.HOT_USAGE]
        agent.hot_topics.assert_not_called()
