"""`/ask`, plain text and `/hot`: the agent answers with tools; the bot only renders."""

from typing import Any, cast

from aiogram import F, Router
from aiogram.exceptions import TelegramBadRequest
from aiogram.filters import Command, CommandObject, StateFilter
from aiogram.types import CallbackQuery, Message
from aiogram.utils.chat_action import ChatActionSender

from homedeck_bot import texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.keyboards import AskCb, RateCb, answer_kb, with_rating
from homedeck_bot.parsing import HOT_PERIODS
from homedeck_bot.replies import callback_message, reply, send_html, toast
from homedeck_common.api import AskRequest, RateAction, Rating
from homedeck_common.errors import ApiError

router = Router(name="ask")
MAX_QUESTION_CHARS = 4000


async def answer_question(
    ctx: BotContext,
    chat_id: int,
    user_id: int,
    question: str,
    new_conversation: bool,
    fresh: bool,
) -> None:
    conversation = None if new_conversation else await ctx.conversations.get(user_id)
    request = AskRequest(
        question=question[:MAX_QUESTION_CHARS], conversation_id=conversation, fresh=fresh
    )
    async with ChatActionSender.typing(bot=ctx.bot, chat_id=chat_id):
        response = await ctx.agent_for(user_id).ask(request)
    await ctx.conversations.set(user_id, response.conversation_id)
    token = await ctx.questions.put({"q": request.question}) if response.cached else None
    markup = answer_kb(response.answer_id, token)
    await send_html(ctx.bot, chat_id, views.ask_answer(response, ctx.tz), markup)


@router.message(Command("ask"))
async def ask_command(message: Message, command: CommandObject, ctx: BotContext) -> None:
    question = (command.args or "").strip()
    if not question:
        await reply(message, texts.ASK_USAGE)
        return
    user_id = message.from_user.id if message.from_user else 0
    await answer_question(
        ctx, message.chat.id, user_id, question, new_conversation=True, fresh=False
    )


@router.callback_query(AskCb.filter())
async def ask_again(query: CallbackQuery, callback_data: AskCb, ctx: BotContext) -> None:
    stored: Any = await ctx.questions.get(callback_data.token)
    message = callback_message(query)
    if message is None or not isinstance(stored, dict) or "q" not in stored:
        await toast(query, texts.ASK_REFRESH_EXPIRED, alert=True)
        return
    await toast(query, texts.WORKING)
    await answer_question(
        ctx,
        message.chat.id,
        query.from_user.id,
        str(cast("dict[str, Any]", stored)["q"]),
        new_conversation=False,
        fresh=True,
    )


RATE_TOASTS: dict[Rating | None, str] = {
    Rating.UP: texts.RATE_SET_UP,
    Rating.DOWN: texts.RATE_SET_DOWN,
    None: texts.RATE_WITHDRAWN,
}


@router.callback_query(RateCb.filter())
async def rate_answer(query: CallbackQuery, callback_data: RateCb, ctx: BotContext) -> None:
    try:
        action = RateAction(callback_data.action)
    except ValueError:
        await toast(query, texts.RATE_UNKNOWN, alert=True)
        return
    try:
        result = await ctx.agent_for(query.from_user.id).rate_answer(callback_data.id, action)
    except ApiError as error:
        if error.code != "not_found":
            raise
        await toast(query, texts.RATE_GONE, alert=True)
        return
    await toast(query, RATE_TOASTS[result.rating])
    message = callback_message(query)
    if message is None:
        return
    markup = with_rating(message.reply_markup, result.answer_id, result.rating)
    try:
        await message.edit_reply_markup(reply_markup=markup)
    except TelegramBadRequest as error:
        if "not modified" not in error.message.lower():
            raise


async def show_hot(message: Message, ctx: BotContext, user_id: int, word: str) -> None:
    period = HOT_PERIODS.get(word.strip().lower() or "week")
    if period is None:
        await reply(message, texts.HOT_USAGE)
        return
    items = await ctx.agent_for(user_id).hot_topics({"period": period, "k": 10})
    await reply(message, views.hot(items))


@router.message(Command("hot"))
async def hot_command(message: Message, command: CommandObject, ctx: BotContext) -> None:
    user_id = message.from_user.id if message.from_user else 0
    await show_hot(message, ctx, user_id, command.args or "week")


@router.message(StateFilter(None), F.text, ~F.text.startswith("/"))
async def plain_text(message: Message, ctx: BotContext) -> None:
    user_id = message.from_user.id if message.from_user else 0
    await answer_question(
        ctx, message.chat.id, user_id, message.text or "", new_conversation=False, fresh=False
    )
