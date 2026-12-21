"""`/interests`: the profile, and adding an example (topic, text, polarity) through a short
dialogue. Only the owner's own words are saved."""

from aiogram import F, Router
from aiogram.filters import Command
from aiogram.fsm.context import FSMContext
from aiogram.types import CallbackQuery, Message
from aiogram.utils.keyboard import InlineKeyboardBuilder

from homedeck_bot import texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.fmt import truncate
from homedeck_bot.keyboards import InterestCb
from homedeck_bot.replies import callback_message, reply, toast
from homedeck_bot.states import InterestFlow
from homedeck_common.api import AddInterestExample

router = Router(name="interests")
MAX_EXAMPLE_CHARS = 1000


async def show_interests(message: Message, ctx: BotContext, user_id: int) -> None:
    view = await ctx.api(user_id).interests()
    builder = InlineKeyboardBuilder()
    if view.topics:
        builder.button(text=texts.INTEREST_ADD, callback_data=InterestCb(action="add"))
    await reply(message, views.interests(view), builder.as_markup() if view.topics else None)


@router.message(Command("interests"))
async def interests_command(message: Message, ctx: BotContext) -> None:
    await show_interests(message, ctx, message.from_user.id if message.from_user else 0)


@router.callback_query(InterestCb.filter())
async def on_interest_button(
    query: CallbackQuery, callback_data: InterestCb, ctx: BotContext, state: FSMContext
) -> None:
    message = callback_message(query)
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    action = callback_data.action
    if action == "add":
        view = await ctx.api(query.from_user.id).interests()
        builder = InlineKeyboardBuilder()
        for index, topic in enumerate(view.topics):
            builder.button(
                text=truncate(topic.name, 40), callback_data=InterestCb(action="topic", idx=index)
            )
        builder.adjust(1)
        await state.set_state(InterestFlow.topic)
        await state.update_data(topics=[topic.name for topic in view.topics])
        await toast(query)
        await reply(message, texts.INTEREST_PICK_TOPIC, builder.as_markup())
    elif action == "topic":
        names = list((await state.get_data()).get("topics", []))
        if not 0 <= callback_data.idx < len(names):
            await toast(query, texts.STALE_BUTTON, alert=True)
            return
        await state.set_state(InterestFlow.text)
        await state.update_data(topic=str(names[callback_data.idx]))
        await toast(query)
        await reply(message, texts.INTEREST_TEXT_PROMPT)
    elif action == "pol":
        data = await state.get_data()
        topic, text = str(data.get("topic", "")), str(data.get("text", ""))
        if not topic or not text:
            await toast(query, texts.STALE_BUTTON, alert=True)
            return
        polarity = "positive" if callback_data.idx == 1 else "negative"
        await ctx.api(query.from_user.id).add_interest_example(
            AddInterestExample(topic=topic, text=text, polarity=polarity)
        )
        await state.clear()
        await toast(query, texts.INTEREST_SAVED)
        await reply(message, texts.INTEREST_SAVED)
    else:
        await toast(query, texts.STALE_BUTTON, alert=True)


@router.message(InterestFlow.text, F.text, ~F.text.startswith("/"))
async def on_example_text(message: Message, state: FSMContext) -> None:
    await state.update_data(text=(message.text or "").strip()[:MAX_EXAMPLE_CHARS])
    await state.set_state(InterestFlow.polarity)
    builder = InlineKeyboardBuilder()
    builder.button(text=texts.INTEREST_POSITIVE, callback_data=InterestCb(action="pol", idx=1))
    builder.button(text=texts.INTEREST_NEGATIVE, callback_data=InterestCb(action="pol", idx=0))
    builder.adjust(2)
    await reply(message, texts.INTEREST_POLARITY_PROMPT, builder.as_markup())
