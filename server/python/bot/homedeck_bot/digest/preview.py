"""The owner's view of a draft: the parts exactly as the channel will show them, then a control
message with the action buttons."""

from zoneinfo import ZoneInfo

from aiogram import Bot

from homedeck_bot import views
from homedeck_bot.keyboards import digest_kb, is_draft
from homedeck_bot.replies import send_html
from homedeck_common.api import DigestView
from homedeck_common.clients import ControlApiClient


async def send_preview(
    bot: Bot, control: ControlApiClient, chat_id: int, view: DigestView, tz: ZoneInfo
) -> None:
    rendering = await control.rendering(view.id)
    for part in rendering.parts_html:
        await send_html(bot, chat_id, part)
    card = views.digest_card(view, tz)
    await send_html(bot, chat_id, card, digest_kb(view) if is_draft(view) else None)
