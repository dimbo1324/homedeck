"""Sending HTML to the owner: long text is split at Telegram's limit, and a message Telegram
refuses to parse is resent as plain text rather than lost."""

from aiogram import Bot
from aiogram.enums import ParseMode
from aiogram.exceptions import TelegramBadRequest
from aiogram.types import CallbackQuery, InlineKeyboardMarkup, LinkPreviewOptions, Message

from homedeck_bot.fmt import split_html, strip_tags
from homedeck_common.logging import get_logger

log = get_logger(__name__)
NO_PREVIEW = LinkPreviewOptions(is_disabled=True)


def _parse_failure(error: TelegramBadRequest) -> bool:
    return "parse entities" in error.message.lower() or "can't parse" in error.message.lower()


def _bot(message: Message) -> Bot:
    bot = message.bot
    if bot is None:
        raise RuntimeError("message is not bound to a bot")
    return bot


async def send_html(
    bot: Bot,
    chat_id: int | str,
    text: str,
    markup: InlineKeyboardMarkup | None = None,
    preview: bool = False,
) -> list[Message]:
    """Sends `text` (Telegram HTML) as one or more messages; `markup` goes under the last."""
    parts = split_html(text) or ["…"]
    sent: list[Message] = []
    for index, part in enumerate(parts):
        keyboard = markup if index == len(parts) - 1 else None
        options = None if preview else NO_PREVIEW
        try:
            sent.append(
                await bot.send_message(
                    chat_id,
                    part,
                    parse_mode=ParseMode.HTML,
                    reply_markup=keyboard,
                    link_preview_options=options,
                )
            )
        except TelegramBadRequest as error:
            if not _parse_failure(error):
                raise
            log.warning("HTML refused by Telegram; resent as plain text")
            sent.append(
                await bot.send_message(
                    chat_id,
                    strip_tags(part),
                    parse_mode=None,
                    reply_markup=keyboard,
                    link_preview_options=options,
                )
            )
    return sent


async def reply(
    message: Message, text: str, markup: InlineKeyboardMarkup | None = None
) -> list[Message]:
    return await send_html(_bot(message), message.chat.id, text, markup)


async def edit_html(
    message: Message, text: str, markup: InlineKeyboardMarkup | None = None
) -> None:
    """Edits a bot message in place; on a too-long text, edits the first part and sends the
    rest below. A 'message is not modified' answer is not an error."""
    parts = split_html(text) or ["…"]
    try:
        await message.edit_text(
            parts[0],
            parse_mode=ParseMode.HTML,
            reply_markup=markup if len(parts) == 1 else None,
            link_preview_options=NO_PREVIEW,
        )
    except TelegramBadRequest as error:
        text_lower = error.message.lower()
        if "not modified" in text_lower:
            return
        if not _parse_failure(error):
            raise
        await message.edit_text(
            strip_tags(parts[0]),
            parse_mode=None,
            reply_markup=markup if len(parts) == 1 else None,
        )
    if len(parts) > 1:
        await send_html(_bot(message), message.chat.id, "\n".join(parts[1:]), markup)


async def toast(query: CallbackQuery, text: str = "", alert: bool = False) -> None:
    await query.answer(text[:190], show_alert=alert)


def callback_message(query: CallbackQuery) -> Message | None:
    """The message a callback's button sits under, when Telegram still has it."""
    message = query.message
    return message if isinstance(message, Message) else None
