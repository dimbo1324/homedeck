"""`/login` and `/logout` (spec F-COL-5). The phone and the code travel to the control API and
nowhere else: they are not stored in the FSM, not logged, and the owner's message is deleted.
The second password is never asked here; it goes through `hdctl telegram login`."""

from aiogram import F, Router
from aiogram.exceptions import TelegramBadRequest
from aiogram.filters import Command
from aiogram.fsm.context import FSMContext
from aiogram.types import Message

from homedeck_bot import texts
from homedeck_bot.context import BotContext
from homedeck_bot.fmt import esc, fmt_duration, truncate
from homedeck_bot.handlers import confirm
from homedeck_bot.parsing import has_code_separators, looks_like_bare_code, normalize_phone
from homedeck_bot.replies import reply
from homedeck_bot.states import LoginFlow
from homedeck_common.api import LoginState
from homedeck_common.logging import get_logger

router = Router(name="login")
log = get_logger(__name__)


def _uid(message: Message) -> int:
    return message.from_user.id if message.from_user else 0


async def _forget(message: Message) -> None:
    try:
        await message.delete()
    except TelegramBadRequest as error:
        log.warning("could not delete a login message", error_type=type(error).__name__)


async def begin_login(message: Message, state: FSMContext) -> None:
    await state.set_state(LoginFlow.phone)
    await reply(message, texts.LOGIN_PHONE_PROMPT)


async def begin_logout(message: Message, ctx: BotContext, user_id: int) -> None:
    await confirm.ask_confirmation(ctx, message, user_id, confirm.LOGOUT, {}, texts.LOGOUT_ASK)


@router.message(Command("login"))
async def login_command(message: Message, state: FSMContext) -> None:
    await begin_login(message, state)


@router.message(Command("logout"))
async def logout_command(message: Message, ctx: BotContext) -> None:
    await begin_logout(message, ctx, _uid(message))


async def _report(message: Message, state: FSMContext, result: LoginState) -> None:
    if result.step == "signed_in":
        await state.clear()
        await reply(message, texts.LOGIN_OK)
    elif result.step == "password_needed":
        await state.clear()
        await reply(message, texts.LOGIN_PASSWORD_NEEDED)
    elif result.step == "code_sent" and result.problem == "code_expired":
        await state.clear()
        await reply(message, texts.LOGIN_FAILED.format(problem=_problem(result)))
    elif result.step == "code_sent":
        await state.set_state(LoginFlow.code)
        text = (
            texts.LOGIN_CODE_PROMPT
            if result.problem is None
            else texts.LOGIN_CODE_AGAIN.format(problem=_problem(result))
        )
        await reply(message, text)
    else:
        await state.clear()
        await reply(message, texts.LOGIN_FAILED.format(problem=_problem(result)))


def _problem(result: LoginState) -> str:
    if result.wait_seconds is not None:
        return texts.LOGIN_WAIT.format(wait=fmt_duration(result.wait_seconds))
    code = result.problem or "неизвестная причина"
    return esc(truncate(texts.LOGIN_PROBLEMS.get(code, code), 160))


@router.message(LoginFlow.phone, F.text, ~F.text.startswith("/"))
async def on_phone(message: Message, ctx: BotContext, state: FSMContext) -> None:
    phone = normalize_phone(message.text or "")
    await _forget(message)
    if phone is None:
        await reply(message, texts.LOGIN_BAD_PHONE)
        return
    result = await ctx.api(_uid(message)).login_start(phone)
    await _report(message, state, result)


@router.message(LoginFlow.code, F.text, ~F.text.startswith("/"))
async def on_code(message: Message, ctx: BotContext, state: FSMContext) -> None:
    text = message.text or ""
    await _forget(message)
    if looks_like_bare_code(text) or not has_code_separators(text):
        await state.clear()
        await reply(message, texts.LOGIN_CODE_NO_SEPARATORS)
        return
    result = await ctx.api(_uid(message)).login_code(text.strip())
    await _report(message, state, result)
