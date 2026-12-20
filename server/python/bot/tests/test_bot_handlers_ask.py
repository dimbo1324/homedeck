import json
from typing import Any

from aiogram.filters import CommandObject
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, ask_response, make_callback, make_message

from homedeck_bot import texts
from homedeck_bot.handlers import ask
from homedeck_bot.keyboards import AskCb
from homedeck_common.api import AskRequest, HotItem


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
        assert bot.sent[0].reply_markup is None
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
        data = markup.inline_keyboard[0][0].callback_data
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
