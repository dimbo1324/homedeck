"""`/status`, `/media`, `/usage`, `/logs`."""

from html import escape

from aiogram import Router
from aiogram.filters import Command, CommandObject
from aiogram.types import Message

from homedeck_bot import texts, views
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


@router.message(Command("status"))
async def status(message: Message, ctx: BotContext) -> None:
    report = await ctx.api(_user_id(message)).status()
    await reply(message, views.status(report, ctx.tz))


@router.message(Command("media"))
async def media(message: Message, ctx: BotContext) -> None:
    queues = await ctx.api(_user_id(message)).media_queues()
    await reply(message, views.media(queues, ctx.tz))


@router.message(Command("usage"))
async def usage(message: Message, ctx: BotContext) -> None:
    api = ctx.api(_user_id(message))
    day = await api.usage("day")
    week = await api.usage("week")
    await reply(message, views.usage(day, week))


@router.message(Command("logs"))
async def logs(message: Message, command: CommandObject, ctx: BotContext) -> None:
    arguments = (command.args or "").split()
    service = normalize_service(arguments[0]) if arguments else None
    if service is None:
        await reply(message, texts.LOGS_USAGE)
        return
    count = (
        parse_count(arguments[1], DEFAULT_LOG_LINES, 1, MAX_LOG_LINES)
        if len(arguments) > 1
        else DEFAULT_LOG_LINES
    )
    result = await ctx.api(_user_id(message)).logs(service, count)
    if not result.lines:
        await reply(message, texts.LOGS_EMPTY)
        return
    body = "\n".join(
        escape(truncate(line, MAX_LOG_LINE_CHARS), quote=False) for line in result.lines
    )
    await reply(message, f"<b>{escape(service)}</b>\n<pre>{body}</pre>")
