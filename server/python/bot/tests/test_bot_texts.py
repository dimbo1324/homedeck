"""The strings of `texts.py`: every placeholder is filled by some caller, every API error code has
a line, and the static HTML is well formed."""

import re
import string
from pathlib import Path

import pytest

from homedeck_bot import texts
from homedeck_bot.fmt import is_balanced

PACKAGE = Path(__file__).resolve().parents[1] / "homedeck_bot"
CONSTANTS = {name: value for name, value in vars(texts).items() if name.isupper()}
STRINGS = {name: value for name, value in CONSTANTS.items() if isinstance(value, str)}
_ALL_FIELDS = {
    name: {field for _, field, _, _ in string.Formatter().parse(value) if field}
    for name, value in STRINGS.items()
}
FORMATTED = {name: fields for name, fields in _ALL_FIELDS.items() if fields}


def source_without_texts() -> str:
    return "\n".join(
        path.read_text(encoding="utf-8")
        for path in PACKAGE.rglob("*.py")
        if path.name != "texts.py"
    )


SOURCES = source_without_texts()


def format_calls(name: str) -> list[str]:
    """The text between the parentheses of every `texts.NAME.format(...)` call."""
    found: list[str] = []
    for match in re.finditer(rf"texts\.{name}\.format\(", SOURCES):
        depth, index = 1, match.end()
        while depth and index < len(SOURCES):
            depth += {"(": 1, ")": -1}.get(SOURCES[index], 0)
            index += 1
        found.append(SOURCES[match.end() : index - 1])
    return found


@pytest.mark.parametrize("name", sorted(STRINGS))
def test_no_string_is_dead(name: str) -> None:
    assert re.search(rf"texts\.{name}\b", SOURCES), f"{name} is never used"


@pytest.mark.parametrize("name", sorted(FORMATTED))
def test_every_placeholder_is_filled_by_a_caller(name: str) -> None:
    calls = format_calls(name)
    assert calls, f"{name} has placeholders but nobody formats it"
    for call in calls:
        keywords = set(re.findall(r"\b(\w+)=", call))
        assert FORMATTED[name] <= keywords, (name, FORMATTED[name] - keywords)


def test_no_template_is_used_unformatted() -> None:
    for name in FORMATTED:
        for use in re.finditer(rf"texts\.{name}\b(?!\.format)", SOURCES):
            pytest.fail(f"{name} is used without .format at offset {use.start()}")


@pytest.mark.parametrize("name", sorted(STRINGS))
def test_static_html_is_balanced(name: str) -> None:
    assert is_balanced(STRINGS[name]), name


@pytest.mark.parametrize("name", sorted(STRINGS))
def test_strings_are_not_empty(name: str) -> None:
    assert STRINGS[name].strip()


def test_every_api_error_code_has_a_line() -> None:
    documented = {
        "unauthorized",
        "forbidden",
        "not_found",
        "bad_request",
        "conflict",
        "confirmation_required",
        "collector_unavailable",
        "upstream",
        "internal",
    }
    client_side = {"timeout", "unavailable", "protocol"}
    assert set(texts.API_ERRORS) == documented | client_side


def test_every_digest_status_has_a_name() -> None:
    from homedeck_common.events import DigestStatus

    assert set(texts.DIGEST_STATUS_NAMES) == {status.value for status in DigestStatus}


def test_every_alert_level_has_an_emoji() -> None:
    assert set(texts.ALERT_EMOJI) == {"info", "warning", "critical"}


def test_every_service_state_has_an_icon() -> None:
    assert set(texts.SERVICE_STATES) == {"up", "late", "down", "unknown"}


def test_the_help_lists_every_registered_command() -> None:
    from homedeck_bot.dispatcher import COMMANDS

    for command in COMMANDS:
        if command.command == "help":
            continue
        assert f"/{command.command}" in texts.HELP, command.command
    for hidden in ("/cancel", "/logout", "/trim"):
        assert hidden in texts.HELP


def test_the_login_prompt_warns_about_separators_and_never_asks_for_the_password() -> None:
    assert "1 2 3 4 5" in texts.LOGIN_CODE_PROMPT
    assert "hdctl telegram login" in texts.LOGIN_PASSWORD_NEEDED
    assert "пароль" not in texts.LOGIN_CODE_PROMPT.lower()
