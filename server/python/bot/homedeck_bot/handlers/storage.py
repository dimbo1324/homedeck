"""`/storage`: the parts of the storage, and the owner's switch to another one. A button names
a part that is attached and online; the plan is read, then confirmed with a button. The server
checks the owner, binds the confirmation to him and audits the switch; nothing here is
reachable from the agent."""

from aiogram import Router
from aiogram.filters import Command
from aiogram.types import CallbackQuery, Message

from homedeck_bot import storage_views, texts
from homedeck_bot.context import BotContext
from homedeck_bot.keyboards import StorageCb, storage_pick_kb, storage_plan_kb
from homedeck_bot.replies import callback_message, edit_html, reply, toast

router = Router(name="storage")


async def show_storage(message: Message, ctx: BotContext, user_id: int) -> None:
    value = await ctx.api(user_id).storage_overview()
    candidates = [part.number for part in value.parts if part.attached and part.online]
    await reply(message, storage_views.overview(value), storage_pick_kb(candidates))


@router.message(Command("storage"))
async def storage_command(message: Message, ctx: BotContext) -> None:
    await show_storage(message, ctx, message.from_user.id if message.from_user else 0)


@router.callback_query(StorageCb.filter())
async def on_storage_button(
    query: CallbackQuery, callback_data: StorageCb, ctx: BotContext
) -> None:
    message = callback_message(query)
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    user_id = query.from_user.id
    action = callback_data.action
    if action == "pick" and callback_data.number > 0:
        await toast(query)
        plan = await ctx.api(user_id).storage_prepare(callback_data.number)
        await edit_html(message, storage_views.plan(plan), storage_plan_kb(plan.token))
    elif action == "ok" and callback_data.token:
        await toast(query, texts.WORKING)
        await edit_html(message, f"<i>{texts.STORAGE_WORKING}</i>")
        result = await ctx.api(user_id).storage_run(callback_data.token)
        await reply(message, storage_views.result(result))
    elif action == "no":
        await toast(query)
        await edit_html(message, texts.STORAGE_CANCELLED)
    else:
        await toast(query, texts.MENU_UNKNOWN, alert=True)
