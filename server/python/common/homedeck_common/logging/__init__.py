"""Logging (`server/docs/logging.md`): JSON lines on standard output in one shape for every
service, Rust or Python (`contracts/logging/`), the same processes with outcomes, one trace id
across services, and the guard that keeps message text, phone numbers, codes, passwords and
tokens out of every line.

The rule: no message text, name, phone number, invitation hash or token in a line. Log
identifiers (`chat_id`, `msg_id`, `sha256`, `url_hash`) as fields; never format a payload into
a message."""

from typing import Any, cast

import structlog
from structlog.typing import EventDict, WrappedLogger

from homedeck_common.logging import trace_id
from homedeck_common.logging.guard import (
    FORBIDDEN_KEYS,
    MAX_VALUE_CHARS,
    REDACTED,
    guard,
    guard_value,
    scrub_text,
)
from homedeck_common.logging.levels import AREAS, LoggingConfig, parse_level
from homedeck_common.logging.processes import note, process, skipped
from homedeck_common.logging.runtime import (
    configure_logging,
    follow,
    refresh,
    service,
    settings,
)

__all__ = [
    "AREAS",
    "FORBIDDEN_KEYS",
    "MAX_VALUE_CHARS",
    "REDACTED",
    "LoggingConfig",
    "bind_context",
    "clear_context",
    "configure_logging",
    "follow",
    "get_logger",
    "guard",
    "guard_value",
    "note",
    "parse_level",
    "privacy_guard",
    "process",
    "refresh",
    "scrub_text",
    "service",
    "settings",
    "skipped",
    "trace_id",
]


def privacy_guard(_logger: WrappedLogger, _method: str, event_dict: EventDict) -> EventDict:
    """The guard as a structlog processor, for a pipeline of one's own."""
    return {key: guard(key, value) for key, value in event_dict.items()}


def get_logger(name: str | None = None) -> structlog.stdlib.BoundLogger:
    return cast("structlog.stdlib.BoundLogger", structlog.get_logger(name))


def bind_context(**values: Any) -> None:
    structlog.contextvars.bind_contextvars(**values)


def clear_context() -> None:
    structlog.contextvars.clear_contextvars()
