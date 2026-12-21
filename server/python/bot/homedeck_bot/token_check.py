"""The bot checks its own token once a day and tells the control API (Q73 item 15): the
control API has no way to Telegram, so only the bot can ask. Only a verdict travels: the
token's value, length or part is never read, logged or sent."""

import asyncio
from typing import Final

from aiogram import Bot
from aiogram.exceptions import TelegramAPIError, TelegramNetworkError, TelegramUnauthorizedError

from homedeck_common.clients import ControlApiClient
from homedeck_common.errors import ApiError
from homedeck_common.logging import get_logger, note, process
from homedeck_common.shutdown import sleep_or_stop

log = get_logger(__name__)

FIRST_DELAY_S: Final = 90.0
EVERY_S: Final = 24 * 3600.0


async def verdict(bot: Bot) -> str:
    """`valid`, `rejected` (Telegram refused the token) or `unknown` (could not ask)."""
    try:
        await bot.get_me()
    except TelegramUnauthorizedError:
        return "rejected"
    except (TelegramNetworkError, TelegramAPIError, TimeoutError):
        return "unknown"
    return "valid"


async def check_once(bot: Bot, control: ControlApiClient) -> str:
    async with process("bot.token_check"):
        found = await verdict(bot)
        note("verdict", found)
        try:
            await control.report_bot_token(found)
        except ApiError as error:
            log.warning("could not report the token check", code=error.code)
        return found


async def run(bot: Bot, control: ControlApiClient, stop: asyncio.Event) -> None:
    if await sleep_or_stop(stop, FIRST_DELAY_S):
        return
    while True:
        await check_once(bot, control)
        if await sleep_or_stop(stop, EVERY_S):
            return
