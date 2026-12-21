"""`/report`: the morning and the weekly report of the system on itself (Q73 items 1 and 11),
fetched from the control API and rendered in Russian. The buttons that say "now" ask the server
to build the report afresh instead of showing the stored one."""

from aiogram import Router
from aiogram.filters import Command
from aiogram.types import CallbackQuery, Message

from homedeck_bot import report_views, texts
from homedeck_bot.context import BotContext
from homedeck_bot.keyboards import ReportCb, report_kb
from homedeck_bot.replies import callback_message, reply, toast

router = Router(name="reports")


async def show_report_menu(message: Message) -> None:
    await reply(message, texts.REPORT_PICK, report_kb())


async def send_report(
    message: Message, ctx: BotContext, user_id: int, weekly: bool, fresh: bool
) -> None:
    api = ctx.api(user_id)
    if weekly:
        report = await api.weekly_report(fresh)
        parts = report_views.weekly(report, ctx.tz)
    else:
        morning = await api.morning_report(fresh)
        parts = [report_views.morning(morning, ctx.tz)]
    for part in parts:
        await reply(message, part)


@router.message(Command("report"))
async def report_command(message: Message) -> None:
    await show_report_menu(message)


@router.callback_query(ReportCb.filter())
async def on_report_button(
    query: CallbackQuery, callback_data: ReportCb, ctx: BotContext
) -> None:
    message = callback_message(query)
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    action = callback_data.action
    if action not in ("m", "w", "mf", "wf"):
        await toast(query, texts.MENU_UNKNOWN, alert=True)
        return
    fresh = action.endswith("f")
    await toast(query, texts.REPORT_BUILDING if fresh else "")
    await send_report(message, ctx, query.from_user.id, action.startswith("w"), fresh)
