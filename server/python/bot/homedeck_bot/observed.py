"""What the owner does, as the log sees it (Q72 item 5): one `bot.command` process per update
that reaches a handler, named by the command, the button's action or the kind of text, never
by the words. A command's arguments, a button's payload and a question are not read here."""

import re
from collections.abc import Awaitable, Callable
from typing import Any, Final

from aiogram import BaseMiddleware
from aiogram.types import CallbackQuery, Message, TelegramObject, Update

from homedeck_common.logging import process

_COMMAND: Final = re.compile(r"^/([A-Za-z][A-Za-z0-9_]{0,31})(?:@\w+)?(?:\s|$)")
_NAME: Final = re.compile(r"[a-z][a-z0-9_]{0,23}")
_STATE: Final = re.compile(r"[A-Za-z0-9_]{1,40}:[A-Za-z0-9_]{1,40}")
BUTTON_PREFIXES: Final = {
    "ch": "chats",
    "dg": "digest",
    "cf": "confirm",
    "sp": "page",
    "jb": "job",
    "aq": "ask_more",
    "st": "settings",
    "in": "interests",
    "mn": "menu",
    "pr": "prompts",
    "cl": "cleanup",
    "sg": "storage",
    "rp": "report",
}
_WITH_ACTION: Final = frozenset({"ch", "dg", "st", "in", "mn", "pr", "cl", "rp", "sg"})
_PRESET_ID: Final = re.compile(r"[a-z0-9_]{1,24}")


def command_name(text: str | None) -> str | None:
    match = _COMMAND.match(text or "")
    return match.group(1).lower() if match else None


def button_name(data: str | None) -> str:
    """`ch:open:key:2` is `chats.open`; `cf:token:1` is `confirm`: the payload stays out."""
    parts = (data or "").split(":")
    prefix = parts[0]
    base = BUTTON_PREFIXES.get(prefix)
    if base is None:
        return "other"
    if prefix == "pr" and len(parts) > 1 and parts[1] == "run":
        return "preset"
    if prefix in _WITH_ACTION and len(parts) > 1 and _NAME.fullmatch(parts[1]):
        return f"{base}.{parts[1]}"
    return base


def button_fields(data: str | None) -> dict[str, str]:
    """`pr:run:<id>:…` carries the preset's id, which is the only thing about it the log keeps."""
    parts = (data or "").split(":")
    if len(parts) > 2 and parts[0] == "pr" and parts[1] == "run" and _PRESET_ID.fullmatch(parts[2]):
        return {"preset": parts[2]}
    return {}


def describe(update: Update, raw_state: str | None, commands: frozenset[str]) -> tuple[str, str]:
    """`(kind, name)`: `command`, `button`, `reply` (text inside a dialog) or `question`. A word
    after a slash that is no command of the bot is the owner's text, so it is not named."""
    callback: CallbackQuery | None = update.callback_query
    if callback is not None:
        return "button", button_name(callback.data)
    message: Message | None = update.message
    command = command_name(message.text if message is not None else None)
    if command is not None:
        return "command", command if command in commands else "unknown"
    if raw_state is not None and _STATE.fullmatch(raw_state):
        return "reply", raw_state
    return ("reply", "dialog") if raw_state is not None else ("question", "")


class CommandLogMiddleware(BaseMiddleware):
    """Registered after the owner check: strangers never reach it."""

    def __init__(self, commands: frozenset[str]) -> None:
        self._commands = commands

    async def __call__(
        self,
        handler: Callable[[TelegramObject, dict[str, Any]], Awaitable[Any]],
        event: TelegramObject,
        data: dict[str, Any],
    ) -> Any:
        if not isinstance(event, Update):
            return await handler(event, data)
        kind, name = describe(event, data.get("raw_state"), self._commands)
        callback = event.callback_query
        fields = button_fields(callback.data) if callback is not None else {}
        async with process("bot.command", kind=kind, name=name, **fields):
            return await handler(event, data)
