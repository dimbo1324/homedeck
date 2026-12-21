"""`/ask`, plain text and `/hot`: the agent answers with tools; the bot only renders."""

from typing import Any, cast

from aiogram import F, Router
from aiogram.filters import Command, CommandObject, StateFilter
from aiogram.types import CallbackQuery, InlineKeyboardMarkup, Message
from aiogram.utils.chat_action import ChatActionSender
from aiogram.utils.keyboard import InlineKeyboardBuilder

from homedeck_bot import texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.keyboards import AskCb
from homedeck_bot.parsing import HOT_PERIODS
from homedeck_bot.replies import callback_message, reply, send_html, toast
from homedeck_common.api import AskRequest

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
    markup: InlineKeyboardMarkup | None = None
    if response.cached:
        token = await ctx.questions.put({"q": request.question})
        builder = InlineKeyboardBuilder()
        builder.button(text=texts.ASK_REFRESH, callback_data=AskCb(token=token))
        markup = builder.as_markup()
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
