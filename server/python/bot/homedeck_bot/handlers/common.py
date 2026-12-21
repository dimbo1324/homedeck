from aiogram import F, Router
from aiogram.filters import Command, CommandStart
from aiogram.fsm.context import FSMContext
from aiogram.types import CallbackQuery, Message

from homedeck_bot import texts
from homedeck_bot.keyboards import open_menu_kb
from homedeck_bot.replies import reply, toast

router = Router(name="common")


async def show_help(message: Message) -> None:
    await reply(message, texts.HELP, open_menu_kb())


async def cancel_dialog(message: Message, state: FSMContext) -> None:
    if await state.get_state() is None:
        await reply(message, texts.NOTHING_TO_CANCEL)
        return
    await state.clear()
    await reply(message, texts.CANCELLED)


@router.message(CommandStart())
async def start(message: Message, state: FSMContext) -> None:
    await state.clear()
    await reply(message, texts.START, open_menu_kb())


@router.message(Command("help"))
async def help_command(message: Message) -> None:
    await show_help(message)


@router.message(Command("cancel"))
async def cancel(message: Message, state: FSMContext) -> None:
    await cancel_dialog(message, state)


@router.callback_query(F.data == "noop")
async def noop(query: CallbackQuery) -> None:
    await toast(query)
