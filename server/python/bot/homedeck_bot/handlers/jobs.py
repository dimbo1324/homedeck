"""`/jobs`: the schedule and "run now"."""

from aiogram import Router
from aiogram.filters import Command
from aiogram.types import CallbackQuery, Message

from homedeck_bot import texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.fmt import esc
from homedeck_bot.keyboards import JobCb, jobs_kb
from homedeck_bot.replies import callback_message, reply, toast

router = Router(name="jobs")


async def show_jobs(message: Message, ctx: BotContext, user_id: int) -> None:
    items = await ctx.api(user_id).jobs()
    await reply(message, views.jobs(items, ctx.tz), jobs_kb(items) if items else None)


@router.message(Command("jobs"))
async def jobs_command(message: Message, ctx: BotContext) -> None:
    await show_jobs(message, ctx, message.from_user.id if message.from_user else 0)


@router.callback_query(JobCb.filter())
async def run_job(query: CallbackQuery, callback_data: JobCb, ctx: BotContext) -> None:
    message = callback_message(query)
    await ctx.api(query.from_user.id).run_job(callback_data.name)
    await toast(query, texts.JOB_STARTED.format(name=callback_data.name))
    if message is not None:
        await reply(message, esc(texts.JOB_STARTED.format(name=callback_data.name)))
