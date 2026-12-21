"""The last line of defence for the privacy of logs (`contracts/logging/guard.json`, the same
list as `server-common`'s `logging/guard.rs`): code logs identifiers only, and this makes a
slip harmless. A field with a forbidden name loses its value, a credential inside a string is
cut out, a long string is cut short."""

import math
import re
from collections.abc import Mapping
from typing import Any, Final, cast

REDACTED: Final = "<redacted>"
MAX_VALUE_CHARS: Final = 500
MAX_DEPTH: Final = 4

FORBIDDEN_KEYS: Final = frozenset(
    {
        "api_hash",
        "authorization",
        "body",
        "bot_token",
        "code",
        "invite",
        "invite_hash",
        "login_code",
        "message_text",
        "msg_text",
        "passwd",
        "password",
        "phone",
        "phone_number",
        "secret",
        "text",
        "token",
    }
)

_PATTERNS: Final = (
    (re.compile(r"\bbot\d{6,}:[A-Za-z0-9_-]{20,}"), "bot<redacted>"),
    (re.compile(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{8,}"), "Bearer <redacted>"),
    (re.compile(r"(?i)(t\.me/(?:\+|joinchat/))[A-Za-z0-9_-]+"), r"\1<redacted>"),
    (re.compile(r"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:@]*:[^/\s@]+@"), r"\1<redacted>@"),
)


def scrub_text(value: str) -> str:
    """Cuts credentials out of a string and caps its length."""
    for pattern, replacement in _PATTERNS:
        value = pattern.sub(replacement, value)
    if len(value) > MAX_VALUE_CHARS:
        value = value[:MAX_VALUE_CHARS] + "…"
    return value


def is_forbidden(name: object) -> bool:
    return isinstance(name, str) and name.lower() in FORBIDDEN_KEYS


def guard_value(value: Any, depth: int = 0) -> Any:
    """A value as it may enter a log line: strings scrubbed, nested mappings and sequences
    guarded the same way; anything that is not JSON becomes its text."""
    if isinstance(value, str):
        return scrub_text(value)
    if isinstance(value, float) and not math.isfinite(value):
        return str(value)
    if value is None or isinstance(value, bool | int | float):
        return value
    if depth >= MAX_DEPTH:
        return scrub_text(str(value))
    if isinstance(value, Mapping):
        mapping = cast("Mapping[Any, Any]", value)
        return {
            str(key): REDACTED if is_forbidden(key) else guard_value(item, depth + 1)
            for key, item in mapping.items()
        }
    if isinstance(value, list | tuple | set | frozenset):
        sequence = cast("list[Any] | tuple[Any, ...]", value)
        return [guard_value(item, depth + 1) for item in sequence]
    return scrub_text(str(value))


def describe_error(error: BaseException) -> str:
    """What an error may say in a log line. Our own exceptions carry messages written to be
    logged; a library's may quote its input (pydantic prints the value that failed, asyncpg
    the argument), so only its class is named."""
    kind = type(error)
    reason = str(error)
    if reason and kind.__module__.startswith("homedeck_"):
        return f"{kind.__name__}: {reason}"
    return kind.__name__


def guard(name: str, value: Any) -> Any:
    """What a field may carry into a log line."""
    return REDACTED if is_forbidden(name) else guard_value(value)
