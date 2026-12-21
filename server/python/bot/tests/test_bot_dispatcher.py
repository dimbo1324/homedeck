"""The whole dispatcher, as the running bot has it. aiogram attaches a router to one
dispatcher only, so it is built once, by the one test that feeds it updates."""

from typing import Any, cast

from aiogram.filters import Command
from aiogram.fsm.storage.memory import MemoryStorage
from bot_helpers import FakeBot, make_callback, make_message, make_update
from common_helpers import Logs

from homedeck_bot.context import BotContext
from homedeck_bot.dispatcher import COMMAND_NAMES, build_dispatcher

STRANGER = 99


async def test_a_stranger_gets_no_reply_from_the_bot_and_the_owner_does(
    bot: FakeBot, ctx: BotContext, control: Any, redis: Any, logs: Logs
) -> None:
    dispatcher = build_dispatcher(ctx, MemoryStorage(), control, redis)
    logs.start("bot")

    for update in [
        make_update(message=make_message(bot, "/help", STRANGER)),
        make_update(message=make_message(bot, "a question of a stranger", STRANGER)),
        make_update(callback=make_callback(bot, "st:mode", STRANGER)),
    ]:
        await dispatcher.feed_update(bot, update)
    assert bot.calls == []
    assert not [line for line in logs.lines() if line.get("process") == "bot.command"]

    await dispatcher.feed_update(bot, make_update(message=make_message(bot, "/help")))
    assert len(bot.sent) == 1
    (done,) = [line for line in logs.lines() if line.get("process") == "bot.command"]
    assert (done["name"], done["outcome"]) == ("help", "ok")

    checks: list[Any] = [
        check.callback
        for router in dispatcher.sub_routers
        for handler in router.message.handlers
        for check in handler.filters or []
    ]
    answered = {
        str(name)
        for check in checks
        if isinstance(check, Command)
        for name in cast("Any", check).commands
    }
    assert answered == COMMAND_NAMES
