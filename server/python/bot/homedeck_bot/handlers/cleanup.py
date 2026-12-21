"""`/cleanup`: the owner removes the system's data, all of it or chosen parts (Q72 item 6). Tick
boxes, read the plan, then confirm: a button for a part, the typed phrase for everything. Every
step is the owner's own message or press and the server audits it; nothing here is reachable from
the agent. The set chosen lives in the buttons (a bit mask), the confirmation token in the
button or, while the phrase is awaited, in the dialogue's data."""

from aiogram import F, Router
from aiogram.filters import Command
from aiogram.fsm.context import FSMContext
from aiogram.types import CallbackQuery, Message

from homedeck_bot import cleanup_views, texts
from homedeck_bot.context import BotContext
from homedeck_bot.fmt import esc
from homedeck_bot.keyboards import (
    CLEANUP_ORDER,
    CleanupCb,
    cleanup_plan_kb,
    cleanup_select_kb,
)
from homedeck_bot.replies import callback_message, edit_html, reply, toast
from homedeck_bot.states import CleanupFlow
from homedeck_common.api import CLEANUP_PHRASE, CleanupTarget, phrase_matches

router = Router(name="cleanup")
EVERYTHING = (1 << len(CLEANUP_ORDER)) - 1


def targets_of(mask: int) -> list[CleanupTarget]:
    return [CleanupTarget(name) for index, name in enumerate(CLEANUP_ORDER) if mask & (1 << index)]


async def show_cleanup(message: Message, ctx: BotContext, user_id: int) -> None:
    overview = await ctx.api(user_id).cleanup_overview()
    await reply(message, cleanup_views.overview(overview, 0, CLEANUP_ORDER), cleanup_select_kb(0))


@router.message(Command("cleanup"))
async def cleanup_command(message: Message, ctx: BotContext) -> None:
    await show_cleanup(message, ctx, message.from_user.id if message.from_user else 0)


async def _reselect(message: Message, ctx: BotContext, user_id: int, mask: int) -> None:
    overview = await ctx.api(user_id).cleanup_overview()
    await edit_html(
        message, cleanup_views.overview(overview, mask, CLEANUP_ORDER), cleanup_select_kb(mask)
    )


async def _prepare(
    message: Message, ctx: BotContext, user_id: int, mask: int, state: FSMContext
) -> None:
    plan = await ctx.api(user_id).cleanup_prepare(targets_of(mask))
    text = cleanup_views.plan(plan)
    if plan.needs_phrase:
        await state.set_state(CleanupFlow.phrase)
        await state.update_data(token=plan.token)
        ask = texts.CLEANUP_PHRASE_ASK.format(phrase=esc(plan.phrase or CLEANUP_PHRASE))
        await edit_html(message, f"{text}\n\n{ask}")
        return
    await edit_html(message, text, cleanup_plan_kb(plan.token))


async def _run(
    message: Message, ctx: BotContext, user_id: int, token: str, phrase: str | None
) -> None:
    await reply(message, texts.CLEANUP_WORKING)
    result = await ctx.api(user_id).cleanup_run(token, phrase)
    await reply(message, cleanup_views.result(result))


@router.callback_query(CleanupCb.filter())
async def on_cleanup_button(
    query: CallbackQuery, callback_data: CleanupCb, ctx: BotContext, state: FSMContext
) -> None:
    message = callback_message(query)
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    user_id = query.from_user.id
    action = callback_data.action
    mask = callback_data.mask & EVERYTHING
    if action == "tg" and 0 <= callback_data.idx < len(CLEANUP_ORDER):
        await toast(query)
        await _reselect(message, ctx, user_id, mask ^ (1 << callback_data.idx))
    elif action == "set":
        await toast(query)
        await _reselect(message, ctx, user_id, mask)
    elif action == "go":
        if mask == 0:
            await toast(query, texts.CLEANUP_GO_ONE, alert=True)
            return
        await toast(query)
        await _prepare(message, ctx, user_id, mask, state)
    elif action == "ok" and callback_data.token:
        await toast(query, texts.WORKING)
        await edit_html(message, f"<i>{texts.CLEANUP_WORKING}</i>")
        result = await ctx.api(user_id).cleanup_run(callback_data.token, None)
        await reply(message, cleanup_views.result(result))
    elif action == "no":
        await toast(query)
        await state.clear()
        await edit_html(message, texts.CLEANUP_CANCELLED)
    else:
        await toast(query, texts.MENU_UNKNOWN, alert=True)


@router.message(CleanupFlow.phrase, F.text, ~F.text.startswith("/"))
async def on_phrase(message: Message, ctx: BotContext, state: FSMContext) -> None:
    token = str((await state.get_data()).get("token", ""))
    if not token:
        await state.clear()
        await reply(message, texts.CLEANUP_PHRASE_LOST)
        return
    typed = message.text or ""
    if not phrase_matches(typed):
        await reply(message, texts.CLEANUP_PHRASE_WRONG.format(phrase=esc(CLEANUP_PHRASE)))
        return
    await state.clear()
    user_id = message.from_user.id if message.from_user else 0
    await _run(message, ctx, user_id, token, typed)
