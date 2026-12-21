"""`/export`: the Markdown notes for Obsidian, written now."""

from aiogram import Router
from aiogram.filters import Command
from aiogram.types import Message

from homedeck_bot import texts
from homedeck_bot.context import BotContext
from homedeck_bot.replies import reply

router = Router(name="export")


async def run_export(message: Message, ctx: BotContext, user_id: int) -> None:
    await reply(message, texts.EXPORT_RUNNING)
    result = await ctx.api(user_id).export_markdown()
    await reply(
        message,
        texts.EXPORT_DONE.format(
            written=result.written, unchanged=result.unchanged, failed=result.failed
        ),
    )


@router.message(Command("export"))
async def export_command(message: Message, ctx: BotContext) -> None:
    await run_export(message, ctx, message.from_user.id if message.from_user else 0)
