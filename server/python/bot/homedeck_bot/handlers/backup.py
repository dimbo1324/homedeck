"""`/backup`: the database backup and the log archive now, with the volumes and their sizes."""

from aiogram import Router
from aiogram.filters import Command
from aiogram.types import Message

from homedeck_bot import cleanup_views, texts
from homedeck_bot.context import BotContext
from homedeck_bot.replies import reply

router = Router(name="backup")


async def run_backup(message: Message, ctx: BotContext, user_id: int) -> None:
    await reply(message, texts.BACKUP_RUNNING)
    result = await ctx.api(user_id).backup_now()
    await reply(message, cleanup_views.backup(result))


@router.message(Command("backup"))
async def backup_command(message: Message, ctx: BotContext) -> None:
    await run_backup(message, ctx, message.from_user.id if message.from_user else 0)
