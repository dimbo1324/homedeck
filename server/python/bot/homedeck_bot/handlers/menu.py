"""`/menu`: every action as buttons. A button runs the very function its command runs; an
action that needs an argument asks for it (a dialogue, ended by /cancel) or offers the choices
as buttons. Opening a group edits the menu message in place; an action's answer is a new message
so the menu stays where it was."""

from collections.abc import Awaitable, Callable
from typing import Final

from aiogram import F, Router
from aiogram.filters import Command
from aiogram.fsm.context import FSMContext
from aiogram.fsm.state import State
from aiogram.types import CallbackQuery, Message

from homedeck_bot import texts
from homedeck_bot.context import BotContext
from homedeck_bot.handlers import (
    ask,
    backup,
    chats,
    cleanup,
    common,
    digests,
    export,
    interests,
    jobs,
    login,
    prompts,
    reports,
    search,
    settings,
    status,
    storage,
)
from homedeck_bot.keyboards import MenuCb, choices_kb, group_kb, home_kb
from homedeck_bot.menu_tree import CHOICES, GROUP_ITEMS, HOME, PROMPTS
from homedeck_bot.replies import callback_message, edit_html, reply, toast
from homedeck_bot.states import MenuFlow

router = Router(name="menu")
DEFAULT_LOG_LINES: Final = status.DEFAULT_LOG_LINES

Action = Callable[[Message, BotContext, int, FSMContext], Awaitable[None]]


async def _ask_for(state: FSMContext, flow_state: State, message: Message, prompt: str) -> None:
    await state.set_state(flow_state)
    await reply(message, prompt)


async def _search(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await _ask_for(state, MenuFlow.search, message, texts.MENU_ASK_SEARCH)


async def _ask(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await _ask_for(state, MenuFlow.ask, message, texts.MENU_ASK_QUESTION)


async def _add(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await _ask_for(state, MenuFlow.add, message, texts.MENU_ASK_CHAT)


async def _digest(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await digests.build_digest(message, ctx, user_id, "")


async def _digests(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await digests.show_digests(message, ctx, user_id)


async def _chats(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await chats.show_chats(message, ctx, user_id)


async def _pause(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await chats.pause_resume(message, ctx, user_id, "", pause=True)


async def _resume(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await chats.pause_resume(message, ctx, user_id, "", pause=False)


async def _usage(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await status.show_usage(message, ctx, user_id)


async def _spending(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await status.show_spending(message, ctx, user_id)


async def _status(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await status.show_status(message, ctx, user_id)


async def _jobs(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await jobs.show_jobs(message, ctx, user_id)


async def _media(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await status.show_media(message, ctx, user_id)


async def _settings(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await settings.show_settings(message, ctx, user_id)


async def _interests(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await interests.show_interests(message, ctx, user_id)


async def _login(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await login.begin_login(message, state)


async def _logout(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await login.begin_logout(message, ctx, user_id)


async def _export(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await export.run_export(message, ctx, user_id)


async def _backup(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await backup.run_backup(message, ctx, user_id)


async def _storage(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await storage.show_storage(message, ctx, user_id)


async def _cleanup(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await cleanup.show_cleanup(message, ctx, user_id)


async def _report(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await reports.show_report_menu(message)


async def _help(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await common.show_help(message)


async def _cancel(message: Message, ctx: BotContext, user_id: int, state: FSMContext) -> None:
    await common.cancel_dialog(message, state)


ACTIONS: Final[dict[str, Action]] = {
    "search": _search,
    "ask": _ask,
    "digest": _digest,
    "digests": _digests,
    "chats": _chats,
    "add": _add,
    "pause": _pause,
    "resume": _resume,
    "usage": _usage,
    "spending": _spending,
    "status": _status,
    "jobs": _jobs,
    "media": _media,
    "settings": _settings,
    "interests": _interests,
    "login": _login,
    "logout": _logout,
    "backup": _backup,
    "export": _export,
    "storage": _storage,
    "cleanup": _cleanup,
    "report": _report,
    "help": _help,
    "cancel": _cancel,
}


async def _run_choice(
    message: Message, ctx: BotContext, user_id: int, item: str, argument: str
) -> None:
    if argument not in CHOICES[item].options:
        await reply(message, texts.MENU_UNKNOWN)
    elif item == "hot":
        await ask.show_hot(message, ctx, user_id, argument)
    elif item == "logs":
        await status.show_logs(message, ctx, user_id, argument, DEFAULT_LOG_LINES)
    else:
        await chats.ask_trim(message, ctx, user_id, argument)


async def show_home(message: Message, edit: bool) -> None:
    if edit:
        await edit_html(message, texts.MENU_HOME, home_kb())
    else:
        await reply(message, texts.MENU_HOME, home_kb())


async def _open_group(message: Message, group: str) -> None:
    body = texts.MENU_GROUP_TEXT.format(
        title=texts.MENU_GROUP_TITLES[group], hint=texts.MENU_GROUP_HINTS[group]
    )
    await edit_html(message, body, group_kb(group))


@router.message(Command("menu"))
async def menu_command(message: Message) -> None:
    await show_home(message, edit=False)


@router.callback_query(MenuCb.filter())
async def on_menu_button(
    query: CallbackQuery, callback_data: MenuCb, ctx: BotContext, state: FSMContext
) -> None:
    message = callback_message(query)
    item = callback_data.item
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    user_id = query.from_user.id
    if item == HOME:
        await toast(query)
        await show_home(message, edit=True)
    elif item == PROMPTS:
        await toast(query)
        await prompts.show_prompts(message, ctx, in_menu=True, edit=True)
    elif item in GROUP_ITEMS:
        await toast(query)
        await _open_group(message, item)
    elif item in CHOICES and not callback_data.arg:
        await toast(query)
        prompt = {
            "hot": texts.MENU_PICK_HOT,
            "logs": texts.MENU_PICK_LOGS,
            "trim": texts.MENU_PICK_TRIM,
        }[item]
        await edit_html(message, prompt, choices_kb(item))
    elif item in CHOICES:
        await toast(query, texts.WORKING)
        await _run_choice(message, ctx, user_id, item, callback_data.arg)
    elif item in ACTIONS:
        await toast(query)
        await ACTIONS[item](message, ctx, user_id, state)
    else:
        await toast(query, texts.MENU_UNKNOWN, alert=True)


@router.message(MenuFlow.search, F.text, ~F.text.startswith("/"))
async def on_search_text(message: Message, ctx: BotContext, state: FSMContext) -> None:
    await state.clear()
    await search.run_search(message, ctx, _uid(message), message.text or "")


@router.message(MenuFlow.ask, F.text, ~F.text.startswith("/"))
async def on_question_text(message: Message, ctx: BotContext, state: FSMContext) -> None:
    await state.clear()
    await ask.answer_question(
        ctx, message.chat.id, _uid(message), message.text or "", new_conversation=True, fresh=False
    )


@router.message(MenuFlow.add, F.text, ~F.text.startswith("/"))
async def on_chat_text(message: Message, ctx: BotContext, state: FSMContext) -> None:
    await state.clear()
    await chats.add_chat(message, ctx, _uid(message), message.text or "")


def _uid(message: Message) -> int:
    return message.from_user.id if message.from_user else 0
