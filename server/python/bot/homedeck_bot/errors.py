"""What the owner sees when a call fails: one short Russian line, never a payload, a token or
a stack trace."""

from aiogram import Bot
from aiogram.types import ErrorEvent

from homedeck_bot import texts
from homedeck_bot.fmt import esc, truncate
from homedeck_bot.replies import send_html
from homedeck_common.errors import ApiError
from homedeck_common.logging import get_logger, note

log = get_logger(__name__)
_WITH_DETAIL = frozenset({"bad_request", "conflict", "upstream"})


def api_error_text(error: ApiError) -> str:
    base = texts.API_ERRORS.get(error.code, texts.API_ERRORS["internal"])
    if error.code in _WITH_DETAIL and error.message:
        return f"{base}: {truncate(error.message, 200)}"
    return base


def _chat_id(event: ErrorEvent) -> int | None:
    update = event.update
    if update.message is not None:
        return update.message.chat.id
    callback = update.callback_query
    if callback is not None and callback.message is not None:
        return callback.message.chat.id
    return None


async def _tell(event: ErrorEvent, bot: Bot, text: str) -> None:
    callback = event.update.callback_query
    if callback is not None:
        await callback.answer(text[:190], show_alert=True)
        return
    chat_id = _chat_id(event)
    if chat_id is not None:
        await send_html(bot, chat_id, esc(text))


async def on_api_error(event: ErrorEvent, bot: Bot) -> bool:
    error = event.exception
    if not isinstance(error, ApiError):
        return False
    log.warning("API call failed", reason=error.code, status=error.status)
    note("api_error", error.code)
    await _tell(event, bot, api_error_text(error))
    return True


async def on_unexpected_error(event: ErrorEvent, bot: Bot) -> bool:
    note("error_type", type(event.exception).__name__)
    log.error("handler failed", error_type=type(event.exception).__name__, exc_info=event.exception)
    await _tell(event, bot, texts.INTERNAL_ERROR)
    return True
