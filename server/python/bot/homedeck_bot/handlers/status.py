"""`/status`, `/media`, `/usage`, `/spending`, `/logs`."""

from html import escape

from aiogram import Router
from aiogram.filters import Command, CommandObject
from aiogram.types import Message

from homedeck_bot import spending_views, texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.fmt import truncate
from homedeck_bot.parsing import normalize_service, parse_count
from homedeck_bot.replies import reply

router = Router(name="status")
MAX_LOG_LINES = 200
DEFAULT_LOG_LINES = 30
MAX_LOG_LINE_CHARS = 400


def _user_id(message: Message) -> int:
    return message.from_user.id if message.from_user else 0


async def show_status(message: Message, ctx: BotContext, user_id: int) -> None:
    report = await ctx.api(user_id).status()
    await reply(message, views.status(report, ctx.tz))


async def show_media(message: Message, ctx: BotContext, user_id: int) -> None:
    queues = await ctx.api(user_id).media_queues()
    await reply(message, views.media(queues, ctx.tz))


async def show_usage(message: Message, ctx: BotContext, user_id: int) -> None:
    api = ctx.api(user_id)
    day = await api.usage("day")
    week = await api.usage("week")
    await reply(message, views.usage(day, week))


async def show_spending(message: Message, ctx: BotContext, user_id: int) -> None:
    report = await ctx.api(user_id).spending()
    await reply(message, spending_views.spending(report))


async def show_logs(
    message: Message, ctx: BotContext, user_id: int, service: str | None, count: int
) -> None:
    if service is None:
        await reply(message, texts.LOGS_USAGE)
        return
    result = await ctx.api(user_id).logs(service, count)
    if not result.lines:
        await reply(message, texts.LOGS_EMPTY)
        return
    body = "\n".join(
        escape(truncate(line, MAX_LOG_LINE_CHARS), quote=False) for line in result.lines
    )
    await reply(message, f"<b>{escape(service)}</b>\n<pre>{body}</pre>")


@router.message(Command("status"))
async def status(message: Message, ctx: BotContext) -> None:
    await show_status(message, ctx, _user_id(message))


@router.message(Command("media"))
async def media(message: Message, ctx: BotContext) -> None:
    await show_media(message, ctx, _user_id(message))


@router.message(Command("usage"))
async def usage(message: Message, ctx: BotContext) -> None:
    await show_usage(message, ctx, _user_id(message))


@router.message(Command("spending"))
async def spending(message: Message, ctx: BotContext) -> None:
    await show_spending(message, ctx, _user_id(message))


@router.message(Command("logs"))
async def logs(message: Message, command: CommandObject, ctx: BotContext) -> None:
    arguments = (command.args or "").split()
    service = normalize_service(arguments[0]) if arguments else None
    count = (
        parse_count(arguments[1], DEFAULT_LOG_LINES, 1, MAX_LOG_LINES)
        if len(arguments) > 1
        else DEFAULT_LOG_LINES
    )
    await show_logs(message, ctx, _user_id(message), service, count)
