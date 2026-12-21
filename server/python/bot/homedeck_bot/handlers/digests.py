"""`/digest`, `/digests` and every button under a draft."""

from typing import Final

from aiogram import F, Router
from aiogram.filters import Command, CommandObject
from aiogram.fsm.context import FSMContext
from aiogram.types import CallbackQuery, Message
from aiogram.utils.keyboard import InlineKeyboardBuilder

from homedeck_bot import texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.digest.preview import send_preview
from homedeck_bot.fmt import esc
from homedeck_bot.keyboards import DigestCb, digests_list_kb
from homedeck_bot.parsing import split_digest_args
from homedeck_bot.replies import callback_message, edit_html, reply, toast
from homedeck_bot.states import DigestEditFlow, DigestRewriteFlow
from homedeck_common.api import BuildDigest, DigestFeedback, EditDigest, RewriteDigest

router = Router(name="digests")
MAX_EDIT_CHARS: Final = 20000
LIST_LIMIT: Final = 10


def _uid(message: Message) -> int:
    return message.from_user.id if message.from_user else 0


async def build_digest(message: Message, ctx: BotContext, user_id: int, arguments: str) -> None:
    period, target = split_digest_args(arguments)
    await ctx.api(user_id).build_digest(BuildDigest(period=period, target=target))
    await reply(message, texts.DIGEST_BUILD_STARTED)


async def show_digests(message: Message, ctx: BotContext, user_id: int) -> None:
    api = ctx.api(user_id)
    mode = await api.digest_mode()
    digests = (await api.list_digests())[:LIST_LIMIT]
    text = views.digests_list(digests, mode.mode.value, mode.auto_publish_after_hours, ctx.tz)
    await reply(message, text, digests_list_kb(digests, mode.mode))


@router.message(Command("digest"))
async def digest_command(message: Message, command: CommandObject, ctx: BotContext) -> None:
    await build_digest(message, ctx, _uid(message), command.args or "")


@router.message(Command("digests"))
async def digests_command(message: Message, ctx: BotContext) -> None:
    await show_digests(message, ctx, _uid(message))


async def _finish(query: CallbackQuery, note: str) -> None:
    message = callback_message(query)
    if message is not None:
        await edit_html(message, f"{message.html_text}\n\n<i>{esc(note)}</i>", None)


@router.callback_query(DigestCb.filter())
async def on_digest_button(
    query: CallbackQuery, callback_data: DigestCb, ctx: BotContext, state: FSMContext
) -> None:
    message = callback_message(query)
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    api = ctx.api(query.from_user.id)
    action, digest_id, number = callback_data.action, callback_data.id, callback_data.n
    if action == "open":
        view = await api.get_digest(digest_id)
        await toast(query)
        await send_preview(ctx.bot, api, message.chat.id, view, ctx.tz)
    elif action == "publish":
        await api.publish_digest(digest_id)
        await toast(query, texts.DIGEST_PUBLISH_REQUESTED)
        await _finish(query, texts.DIGEST_PUBLISH_REQUESTED)
    elif action == "reject":
        await api.reject_digest(digest_id)
        await toast(query, texts.DIGEST_REJECTED)
        await _finish(query, texts.DIGEST_REJECTED)
    elif action == "rm":
        view = await api.remove_digest_item(digest_id, number)
        await toast(query, texts.DIGEST_ITEM_REMOVED.format(n=number))
        await _finish(query, texts.DIGEST_ITEM_REMOVED.format(n=number))
        await send_preview(ctx.bot, api, message.chat.id, view, ctx.tz)
    elif action in {"up", "down"}:
        await api.digest_feedback(digest_id, DigestFeedback(item_no=number, verdict=action))
        await toast(query, texts.DIGEST_FEEDBACK_THANKS)
    elif action == "edit":
        await state.set_state(DigestEditFlow.text)
        await state.update_data(digest_id=digest_id)
        await toast(query)
        await reply(message, texts.DIGEST_EDIT_PROMPT)
    elif action == "rewrite":
        await state.set_state(DigestRewriteFlow.instructions)
        await state.update_data(digest_id=digest_id)
        builder = InlineKeyboardBuilder()
        builder.button(
            text=texts.DIGEST_REWRITE_NO_WISHES,
            callback_data=DigestCb(action="rewrite0", id=digest_id),
        )
        await toast(query)
        await reply(message, texts.DIGEST_REWRITE_PROMPT, builder.as_markup())
    elif action == "rewrite0":
        await state.clear()
        await api.rewrite_digest(digest_id, RewriteDigest())
        await toast(query, texts.DIGEST_REWRITE_STARTED)
        await _finish(query, texts.DIGEST_REWRITE_STARTED)
    else:
        await toast(query, texts.STALE_BUTTON, alert=True)


@router.message(DigestEditFlow.text, F.text, ~F.text.startswith("/"))
async def on_edit_text(message: Message, ctx: BotContext, state: FSMContext) -> None:
    content = message.text or ""
    if len(content) > MAX_EDIT_CHARS:
        await reply(message, texts.DIGEST_EDIT_TOO_LONG)
        return
    digest_id = int((await state.get_data()).get("digest_id", 0))
    api = ctx.api(_uid(message))
    view = await api.edit_digest(digest_id, EditDigest(content_md=content))
    await state.clear()
    await reply(message, texts.DIGEST_EDITED)
    await send_preview(ctx.bot, api, message.chat.id, view, ctx.tz)


@router.message(DigestRewriteFlow.instructions, F.text, ~F.text.startswith("/"))
async def on_rewrite_instructions(message: Message, ctx: BotContext, state: FSMContext) -> None:
    digest_id = int((await state.get_data()).get("digest_id", 0))
    await state.clear()
    body = RewriteDigest(instructions=(message.text or "")[:1000])
    await ctx.api(_uid(message)).rewrite_digest(digest_id, body)
    await reply(message, texts.DIGEST_REWRITE_STARTED)
