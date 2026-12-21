# pyright: basic, reportPrivateImportUsage=false
"""What the owner's actions write to the log: the command, the button's action or the kind of
text, how long it took and how it ended; never the words, an argument or a payload."""

import json
from types import SimpleNamespace
from typing import Any

import pytest
from aiogram.types import ErrorEvent
from bot_helpers import (
    FakeBot,
    digest_view,
    make_callback,
    make_message,
    make_update,
)
from common_helpers import Logs, check_line

from homedeck_bot.digest.publisher import DigestPublisher, PublishOutcome
from homedeck_bot.dispatcher import COMMAND_NAMES
from homedeck_bot.errors import on_api_error
from homedeck_bot.observed import (
    CommandLogMiddleware,
    button_fields,
    button_name,
    command_name,
    describe,
)
from homedeck_common.errors import ApiError

ALLOWED = {
    "ts", "level", "service", "target", "msg", "trace", "process", "within", "outcome",
    "elapsed_ms", "error", "kind", "name", "api_error", "error_type", "hits", "digest_id",
    "result", "parts", "mode", "status", "reason", "preset",
}  # fmt: skip
WORDS = ["пароль от банка", "super secret question", "hunter2", "SECRETKEY"]


def check_all(logs: Logs) -> None:
    text = json.dumps(logs.lines(), ensure_ascii=False)
    for word in WORDS:
        assert word not in text, word
    for line in logs.lines():
        check_line(line)
        assert set(line) <= ALLOWED, set(line) - ALLOWED


class Handler:
    def __init__(self, error: Exception | None = None) -> None:
        self.error = error

    async def __call__(self, event: Any, data: dict[str, Any]) -> str:
        if self.error is not None:
            raise self.error
        return "handled"


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("/status", "status"),
        ("/Search@my_bot banks in Uruguay", "search"),
        ("/ask  super secret question", "ask"),
        ("hello", None),
        ("/ not a command", None),
        (None, None),
    ],
)
def test_the_name_of_a_command(text: str | None, expected: str | None) -> None:
    assert command_name(text) == expected


@pytest.mark.parametrize(
    ("data", "expected"),
    [
        ("ch:open:SECRETKEY:2", "chats.open"),
        ("dg:publish:12:0", "digest.publish"),
        ("cf:SECRETKEY:1", "confirm"),
        ("jb:digest_weekly", "job"),
        ("sp:SECRETKEY:3", "page"),
        ("mn:search:", "menu.search"),
        ("mn:logs:control-api", "menu.logs"),
        ("mn:Bad Item!:", "menu"),
        ("pr:run:week:0:0", "preset"),
        ("pr:page::1:0", "prompts.page"),
        ("pr:run", "preset"),
        ("pr", "prompts"),
        ("noop", "other"),
        ("ch:Bad Action!:x", "chats"),
        (None, "other"),
    ],
)
def test_the_name_of_a_button_never_holds_its_payload(data: str | None, expected: str) -> None:
    assert button_name(data) == expected


def test_what_kind_of_update_it_is(bot: FakeBot) -> None:
    assert describe(make_update(message=make_message(bot, "/hot")), None, COMMAND_NAMES) == (
        "command",
        "hot",
    )
    typo = make_update(message=make_message(bot, "/hunter2 my password"))
    assert describe(typo, None, COMMAND_NAMES) == ("command", "unknown")
    assert describe(make_update(message=make_message(bot, "why?")), None, COMMAND_NAMES) == (
        "question",
        "",
    )
    assert describe(
        make_update(message=make_message(bot, "123456")), "LoginStates:code", COMMAND_NAMES
    ) == (
        "reply",
        "LoginStates:code",
    )
    assert describe(make_update(callback=make_callback(bot, "dg:up:1:2")), None, COMMAND_NAMES) == (
        "button",
        "digest.up",
    )


async def test_a_command_is_one_info_line_without_its_words(bot: FakeBot, logs: Logs) -> None:
    logs.start("bot")
    update = make_update(message=make_message(bot, "/ask super secret question hunter2"))
    assert await CommandLogMiddleware(COMMAND_NAMES)(Handler(), update, {}) == "handled"
    (line,) = logs.lines()
    assert (line["process"], line["kind"], line["name"], line["outcome"]) == (
        "bot.command",
        "command",
        "ask",
        "ok",
    )
    check_all(logs)


async def test_a_plain_text_is_a_question_and_a_button_has_its_action(
    bot: FakeBot, logs: Logs
) -> None:
    logs.start("bot")
    middleware = CommandLogMiddleware(COMMAND_NAMES)
    await middleware(Handler(), make_update(message=make_message(bot, "пароль от банка")), {})
    await middleware(Handler(), make_update(callback=make_callback(bot, "ch:open:SECRETKEY:1")), {})
    first, second = logs.lines()
    assert (first["kind"], first["name"]) == ("question", "")
    assert (second["kind"], second["name"]) == ("button", "chats.open")
    check_all(logs)


async def test_a_failing_handler_is_a_failed_command(bot: FakeBot, logs: Logs) -> None:
    logs.start("bot")
    update = make_update(message=make_message(bot, "/status"))
    with pytest.raises(RuntimeError):
        await CommandLogMiddleware(COMMAND_NAMES)(Handler(RuntimeError("boom")), update, {})
    assert logs.last()["outcome"] == "failed"


async def test_an_api_error_the_dispatcher_answers_is_noted_on_the_command(
    bot: FakeBot, logs: Logs
) -> None:
    logs.start("bot")
    update = make_update(message=make_message(bot, "/status"))
    event = ErrorEvent(update=update, exception=ApiError(503, "unavailable", "down"))

    class Answering:
        async def __call__(self, _event: Any, data: dict[str, Any]) -> bool:
            return await on_api_error(event, bot)

    await CommandLogMiddleware(COMMAND_NAMES)(Answering(), update, {})
    done = next(line for line in logs.lines() if line["msg"] == "finished")
    assert done["api_error"] == "unavailable"
    check_all(logs)


async def test_strangers_are_not_logged_by_it(bot: FakeBot, logs: Logs) -> None:
    logs.start("bot")
    await CommandLogMiddleware(COMMAND_NAMES)(Handler(), SimpleNamespace(), {})  # pyright: ignore[reportArgumentType]
    assert logs.lines() == []


async def test_a_digest_that_is_already_published_is_skipped(
    bot: FakeBot, control: Any, redis: Any, logs: Logs
) -> None:
    logs.start("bot")
    control.get_digest.return_value = digest_view(status="published")
    publisher = DigestPublisher(bot, control, redis, None, (1,))  # pyright: ignore[reportArgumentType]
    assert await publisher.publish(12) is PublishOutcome.ALREADY_PUBLISHED
    (line,) = logs.lines()
    assert (line["process"], line["digest_id"], line["outcome"]) == (
        "bot.digest_publish",
        12,
        "skipped",
    )
    assert line["result"] == "already_published"
    check_all(logs)


@pytest.mark.parametrize(
    ("data", "expected"),
    [
        ("pr:run:week_report:0:0", {"preset": "week_report"}),
        ("pr:run:Bad Id:0:0", {}),
        ("pr:run:" + "x" * 25 + ":0:0", {}),
        ("pr:page::1:0", {}),
        ("mn:search:", {}),
        (None, {}),
    ],
)
def test_only_a_valid_preset_id_becomes_a_field(data: str | None, expected: dict[str, str]) -> None:
    assert button_fields(data) == expected


async def test_a_preset_press_is_logged_by_its_id_and_never_by_its_prompt(
    bot: FakeBot, logs: Logs
) -> None:
    logs.start("bot")
    middleware = CommandLogMiddleware(COMMAND_NAMES)
    await middleware(
        Handler(), make_update(callback=make_callback(bot, "pr:run:week_report:0:1")), {}
    )
    await middleware(Handler(), make_update(callback=make_callback(bot, "mn:search:")), {})
    preset, menu = logs.lines()
    assert (preset["kind"], preset["name"], preset["preset"]) == (
        "button",
        "preset",
        "week_report",
    )
    assert (menu["name"], "preset" in menu) == ("menu.search", False)
    check_all(logs)
