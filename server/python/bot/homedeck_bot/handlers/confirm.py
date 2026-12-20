"""Dangerous actions (delete a chat, trim, log out, auto mode, dropping local_only) happen only
behind a confirmation button that lives 60 s (spec §6.12). The bot sends `"confirm": true` to
the control API only after the owner pressed it."""

from collections.abc import Awaitable, Callable
from typing import Any, Final

from aiogram import Router
from aiogram.types import CallbackQuery, Message

from homedeck_bot import texts
from homedeck_bot.context import BotContext
from homedeck_bot.fmt import esc
from homedeck_bot.keyboards import ConfirmCb, api_key, confirm_kb, find_by_key
from homedeck_bot.replies import callback_message, edit_html, reply, toast
from homedeck_common.api import UpdateChat
from homedeck_common.logging import get_logger
from homedeck_common.settings import DigestMode

router = Router(name="confirm")
log = get_logger(__name__)

CHAT_DELETE: Final = "chat_delete"
CHAT_LOCAL_OFF: Final = "chat_local_off"
TRIM: Final = "trim"
LOGOUT: Final = "logout"
DIGEST_AUTO: Final = "digest_auto"

Executor = Callable[[BotContext, int, dict[str, Any]], Awaitable[str]]


async def _delete_chat(ctx: BotContext, user_id: int, params: dict[str, Any]) -> str:
    await ctx.api(user_id).delete_chat(str(params["key"]), confirm=True)
    return texts.DELETE_DONE


async def _local_off(ctx: BotContext, user_id: int, params: dict[str, Any]) -> str:
    api = ctx.api(user_id)
    chats = await api.list_chats()
    chat = find_by_key(chats, str(params["key"]))
    if chat is None:
        return texts.CHAT_NOT_FOUND
    await api.update_chat(api_key(chat), UpdateChat(local_only=False))
    return texts.LOCAL_OFF_DONE


async def _trim(ctx: BotContext, user_id: int, params: dict[str, Any]) -> str:
    chat = params.get("chat")
    await ctx.api(user_id).trim(int(params["percent"]), str(chat) if chat else None, confirm=True)
    return texts.TRIM_DONE


async def _logout(ctx: BotContext, user_id: int, params: dict[str, Any]) -> str:
    await ctx.api(user_id).logout(confirm=True)
    return texts.LOGOUT_DONE


async def _digest_auto(ctx: BotContext, user_id: int, params: dict[str, Any]) -> str:
    api = ctx.api(user_id)
    current = await api.digest_mode()
    await api.set_digest_mode(DigestMode.AUTO, current.auto_publish_after_hours, confirm=True)
    return texts.DIGEST_MODE_SET.format(mode=DigestMode.AUTO.value)


EXECUTORS: Final[dict[str, Executor]] = {
    CHAT_DELETE: _delete_chat,
    CHAT_LOCAL_OFF: _local_off,
    TRIM: _trim,
    LOGOUT: _logout,
    DIGEST_AUTO: _digest_auto,
}


async def ask_confirmation(
    ctx: BotContext,
    message: Message,
    user_id: int,
    action: str,
    params: dict[str, Any],
    question: str,
) -> None:
    token = await ctx.confirmations.create(user_id, action, params)
    await reply(message, f"{question}\n\n<i>{texts.CONFIRM_NOTE}</i>", confirm_kb(token))


@router.callback_query(ConfirmCb.filter())
async def on_confirm(query: CallbackQuery, callback_data: ConfirmCb, ctx: BotContext) -> None:
    message = callback_message(query)
    pending = await ctx.confirmations.consume(callback_data.token, query.from_user.id)
    if pending is None:
        await toast(query, texts.CONFIRM_EXPIRED, alert=True)
        if message is not None:
            await edit_html(message, f"<i>{texts.CONFIRM_EXPIRED}</i>")
        return
    if not callback_data.yes:
        await toast(query)
        if message is not None:
            await edit_html(message, texts.CONFIRM_CANCELLED)
        return
    executor = EXECUTORS.get(pending.action)
    if executor is None:
        log.error("unknown confirmed action", action=pending.action)
        await toast(query, texts.INTERNAL_ERROR, alert=True)
        return
    await toast(query, texts.WORKING)
    result = await executor(ctx, query.from_user.id, pending.params)
    if message is not None:
        await edit_html(message, esc(result))
