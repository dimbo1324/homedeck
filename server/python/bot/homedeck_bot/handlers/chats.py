"""`/chats`, `/add`, `/pause`, `/resume`, `/trim` and the per-chat buttons."""

from collections.abc import Sequence

from aiogram import F, Router
from aiogram.filters import Command, CommandObject
from aiogram.fsm.context import FSMContext
from aiogram.types import CallbackQuery, Message

from homedeck_bot import texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.fmt import esc
from homedeck_bot.handlers import confirm
from homedeck_bot.keyboards import (
    ChatCb,
    api_key,
    chat_card_kb,
    chat_key,
    chat_label,
    chats_list_kb,
    find_by_key,
)
from homedeck_bot.parsing import is_invitation, is_reference, parse_count, parse_tags
from homedeck_bot.replies import callback_message, edit_html, reply, toast
from homedeck_bot.states import TagsFlow
from homedeck_common.api import AddChat, ChatView, RecheckRequest, UpdateChat
from homedeck_common.logging import get_logger

router = Router(name="chats")
log = get_logger(__name__)


def _uid(message: Message) -> int:
    return message.from_user.id if message.from_user else 0


def match_chats(chats: Sequence[ChatView], query: str) -> list[ChatView]:
    """Chats a typed name refers to: an exact id, username or name first, else a title
    substring."""
    needle = query.strip().lstrip("@").lower()
    exact = [
        chat
        for chat in chats
        if needle
        in {
            str(chat.chat_id),
            (chat.username or "").lower(),
            (chat.name or "").lower(),
            (chat.title or "").lower(),
        }
    ]
    if exact:
        return exact
    return [chat for chat in chats if needle in chat_label(chat).lower()]


async def _resolve(ctx: BotContext, message: Message, user_id: int, query: str) -> ChatView | None:
    chats = await ctx.api(user_id).list_chats()
    found = match_chats(chats, query)
    if len(found) == 1:
        return found[0]
    if not found:
        await reply(message, texts.CHAT_NOT_FOUND)
        return None
    names = "\n".join(f"• {esc(chat_label(chat))}" for chat in found[:10])
    await reply(message, f"{texts.CHAT_AMBIGUOUS}\n{names}")
    return None


async def show_chats(message: Message, ctx: BotContext, user_id: int) -> None:
    chats = await ctx.api(user_id).list_chats()
    if not chats:
        await reply(message, texts.CHATS_EMPTY)
        return
    await reply(message, views.chats_overview(chats), chats_list_kb(chats, 0))


async def add_chat(message: Message, ctx: BotContext, user_id: int, text: str) -> None:
    reference = text.strip()
    if not reference:
        await reply(message, texts.ADD_USAGE)
        return
    if not is_reference(reference):
        await reply(message, texts.ADD_BAD_REFERENCE)
        return
    if is_invitation(reference):
        try:
            await message.delete()
        except Exception as error:
            log.warning("could not delete the invitation message", error_type=type(error).__name__)
    chat = await ctx.api(user_id).add_chat(AddChat(reference=reference))
    await reply(message, f"{texts.ADD_DONE}\n\n{views.chat_card(chat, ctx.tz)}")


@router.message(Command("chats"))
async def chats_command(message: Message, ctx: BotContext) -> None:
    await show_chats(message, ctx, _uid(message))


@router.message(Command("add"))
async def add_command(message: Message, command: CommandObject, ctx: BotContext) -> None:
    await add_chat(message, ctx, _uid(message), command.args or "")


async def pause_resume(
    message: Message, ctx: BotContext, user_id: int, text: str, pause: bool
) -> None:
    api = ctx.api(user_id)
    query = text.strip()
    if not query:
        await (api.pause() if pause else api.resume())
        await reply(message, texts.PAUSE_ALL if pause else texts.RESUME_ALL)
        return
    chat = await _resolve(ctx, message, user_id, query)
    if chat is None:
        return
    await (api.pause(api_key(chat)) if pause else api.resume(api_key(chat)))
    await reply(message, texts.PAUSE_ONE if pause else texts.RESUME_ONE)


@router.message(Command("pause"))
async def pause_command(message: Message, command: CommandObject, ctx: BotContext) -> None:
    await pause_resume(message, ctx, _uid(message), command.args or "", pause=True)


@router.message(Command("resume"))
async def resume_command(message: Message, command: CommandObject, ctx: BotContext) -> None:
    await pause_resume(message, ctx, _uid(message), command.args or "", pause=False)


async def ask_trim(message: Message, ctx: BotContext, user_id: int, text: str) -> None:
    arguments = text.split(maxsplit=1)
    percent = parse_count(arguments[0], 0, 0, 100) if arguments else 0
    if not 1 <= percent <= 99:
        await reply(message, texts.TRIM_USAGE)
        return
    target: ChatView | None = None
    if len(arguments) > 1:
        target = await _resolve(ctx, message, user_id, arguments[1])
        if target is None:
            return
    scope = f"в чате «{esc(chat_label(target))}»" if target else texts.TRIM_SCOPE_ALL
    params: dict[str, object] = {"percent": percent, "chat": api_key(target) if target else None}
    await confirm.ask_confirmation(
        ctx,
        message,
        user_id,
        confirm.TRIM,
        params,
        texts.TRIM_ASK.format(percent=percent, scope=scope),
    )


@router.message(Command("trim"))
async def trim_command(message: Message, command: CommandObject, ctx: BotContext) -> None:
    await ask_trim(message, ctx, _uid(message), (command.args or "").strip())


@router.callback_query(ChatCb.filter())
async def on_chat_button(
    query: CallbackQuery, callback_data: ChatCb, ctx: BotContext, state: FSMContext
) -> None:
    message = callback_message(query)
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    user_id = query.from_user.id
    api = ctx.api(user_id)
    chats = await api.list_chats()
    action, page = callback_data.action, callback_data.page
    if action == "page":
        await edit_html(message, views.chats_overview(chats), chats_list_kb(chats, page))
        await toast(query)
        return
    chat = find_by_key(chats, callback_data.key)
    if chat is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    key = api_key(chat)
    if action == "open":
        await edit_html(message, views.chat_card(chat, ctx.tz), chat_card_kb(chat, page))
        await toast(query)
    elif action in {"pause", "resume", "recheck"}:
        if action == "pause":
            await api.pause(key)
        elif action == "resume":
            await api.resume(key)
        else:
            await api.recheck(key, RecheckRequest())
        done = {
            "pause": texts.PAUSE_ONE,
            "resume": texts.RESUME_ONE,
            "recheck": texts.RECHECK_STARTED,
        }
        await toast(query, done[action])
        fresh = find_by_key(await api.list_chats(), chat_key(chat)) or chat
        await edit_html(message, views.chat_card(fresh, ctx.tz), chat_card_kb(fresh, page))
    elif action == "tags":
        await state.set_state(TagsFlow.tags)
        await state.update_data(chat_key=chat_key(chat))
        await toast(query)
        await reply(message, texts.TAGS_PROMPT)
    elif action == "local":
        if chat.local_only:
            await toast(query)
            await confirm.ask_confirmation(
                ctx,
                message,
                user_id,
                confirm.CHAT_LOCAL_OFF,
                {"key": chat_key(chat)},
                f"{esc(chat_label(chat))}\n{texts.LOCAL_OFF_ASK}",
            )
        else:
            updated = await api.update_chat(key, UpdateChat(local_only=True))
            await toast(query, texts.LOCAL_ON)
            await edit_html(message, views.chat_card(updated, ctx.tz), chat_card_kb(updated, page))
    elif action == "delete":
        await toast(query)
        await confirm.ask_confirmation(
            ctx,
            message,
            user_id,
            confirm.CHAT_DELETE,
            {"key": key},
            f"{esc(chat_label(chat))}\n{texts.DELETE_ASK}",
        )
    else:
        await toast(query, texts.STALE_BUTTON, alert=True)


@router.message(TagsFlow.tags, F.text, ~F.text.startswith("/"))
async def on_tags(message: Message, ctx: BotContext, state: FSMContext) -> None:
    data = await state.get_data()
    key = str(data.get("chat_key", ""))
    api = ctx.api(_uid(message))
    chat = find_by_key(await api.list_chats(), key)
    if chat is None:
        await state.clear()
        await reply(message, texts.CHAT_NOT_FOUND)
        return
    updated = await api.update_chat(api_key(chat), UpdateChat(tags=parse_tags(message.text or "")))
    await state.clear()
    await reply(message, f"{texts.TAGS_SAVED}\n\n{views.chat_card(updated, ctx.tz)}")
