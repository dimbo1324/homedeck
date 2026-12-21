"""`/settings` and the digest-mode toggle shared with `/digests`."""

from typing import Final

from aiogram import F, Router
from aiogram.filters import Command
from aiogram.fsm.context import FSMContext
from aiogram.types import CallbackQuery, Message

from homedeck_bot import texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.handlers import confirm
from homedeck_bot.keyboards import SettingsCb, settings_kb
from homedeck_bot.parsing import is_channel
from homedeck_bot.replies import callback_message, edit_html, reply, toast
from homedeck_bot.states import SettingsFlow
from homedeck_common.api import SettingsPatch
from homedeck_common.settings import DigestMode

router = Router(name="settings")
MIN_HOURS: Final = 1
MAX_HOURS: Final = 72


def _uid(message: Message) -> int:
    return message.from_user.id if message.from_user else 0


async def show_settings(message: Message, ctx: BotContext, user_id: int) -> None:
    view = await ctx.api(user_id).settings()
    await reply(message, views.settings(view, ctx.tz), settings_kb(view))


@router.message(Command("settings"))
async def settings_command(message: Message, ctx: BotContext) -> None:
    await show_settings(message, ctx, _uid(message))


@router.callback_query(SettingsCb.filter())
async def on_settings_button(
    query: CallbackQuery, callback_data: SettingsCb, ctx: BotContext, state: FSMContext
) -> None:
    message = callback_message(query)
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    api = ctx.api(query.from_user.id)
    action = callback_data.action
    current = await api.settings()
    if action == "mode":
        await toast(query)
        if current.digest_mode is DigestMode.AUTO:
            await api.set_digest_mode(DigestMode.MANUAL, current.auto_publish_after_hours)
            await reply(message, texts.DIGEST_MODE_SET.format(mode=DigestMode.MANUAL.value))
        else:
            question = texts.DIGEST_MODE_AUTO_ASK.format(hours=current.auto_publish_after_hours)
            await confirm.ask_confirmation(
                ctx, message, query.from_user.id, confirm.DIGEST_AUTO, {}, question
            )
        return
    if action == "target":
        await state.set_state(SettingsFlow.target)
        await toast(query)
        await reply(message, texts.SETTINGS_TARGET_PROMPT)
        return
    patch = SettingsPatch()
    if action in {"hours_down", "hours_up"}:
        step = -1 if action == "hours_down" else 1
        hours = min(max(current.auto_publish_after_hours + step, MIN_HOURS), MAX_HOURS)
        patch = SettingsPatch(auto_publish_after_hours=hours)
    elif action in {"thr_down", "thr_up"}:
        step = -0.05 if action == "thr_down" else 0.05
        threshold = round(min(max(current.relevance_threshold + step, 0.0), 1.0), 2)
        patch = SettingsPatch(relevance_threshold=threshold)
    else:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    updated = await api.patch_settings(patch)
    await toast(query, texts.SETTINGS_SAVED)
    await edit_html(message, views.settings(updated, ctx.tz), settings_kb(updated))


@router.message(SettingsFlow.target, F.text, ~F.text.startswith("/"))
async def on_target(message: Message, ctx: BotContext, state: FSMContext) -> None:
    target = (message.text or "").strip()
    if not is_channel(target):
        await reply(message, texts.SETTINGS_TARGET_BAD)
        return
    await state.clear()
    updated = await ctx.api(_uid(message)).patch_settings(SettingsPatch(default_target=target))
    await reply(message, texts.SETTINGS_SAVED)
    await reply(message, views.settings(updated, ctx.tz), settings_kb(updated))
