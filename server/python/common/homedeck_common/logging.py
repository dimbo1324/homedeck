"""structlog setup: JSON lines on stdout, standard-library records routed through the same
pipeline, and a guard that keeps message text, phone numbers, codes, passwords and tokens
out of every record (conventions: logs carry identifiers only)."""

import logging as stdlib_logging
import os
import re
import sys
from collections.abc import Mapping
from typing import Any, cast

import structlog
from structlog.typing import EventDict, Processor, WrappedLogger

FORBIDDEN_KEYS = frozenset(
    {
        "text",
        "message_text",
        "msg_text",
        "body",
        "phone",
        "phone_number",
        "code",
        "login_code",
        "password",
        "passwd",
        "token",
        "bot_token",
        "api_hash",
        "secret",
        "authorization",
        "invite",
        "invite_hash",
    }
)
REDACTED = "<redacted>"

_BOT_TOKEN = re.compile(r"\bbot\d{6,}:[A-Za-z0-9_-]{20,}")
_BEARER = re.compile(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{8,}")
_INVITE = re.compile(r"(?i)(t\.me/(?:\+|joinchat/))[A-Za-z0-9_-]+")
_LEVELS = {
    "trace": stdlib_logging.DEBUG,
    "debug": stdlib_logging.DEBUG,
    "info": stdlib_logging.INFO,
    "warn": stdlib_logging.WARNING,
    "warning": stdlib_logging.WARNING,
    "error": stdlib_logging.ERROR,
    "critical": stdlib_logging.CRITICAL,
}
_NOISY = ("httpx", "httpcore", "aiohttp.access", "nats")


def scrub_text(value: str) -> str:
    value = _BOT_TOKEN.sub("bot<redacted>", value)
    value = _BEARER.sub("Bearer <redacted>", value)
    return _INVITE.sub(r"\1<redacted>", value)


def _scrub(value: Any, depth: int = 0) -> Any:
    if isinstance(value, str):
        return scrub_text(value)
    if depth >= 4:
        return value
    if isinstance(value, Mapping):
        mapping = cast("Mapping[Any, Any]", value)
        return {
            key: REDACTED
            if isinstance(key, str) and key.lower() in FORBIDDEN_KEYS
            else _scrub(item, depth + 1)
            for key, item in mapping.items()
        }
    if isinstance(value, list | tuple):
        sequence = cast("list[Any] | tuple[Any, ...]", value)
        return [_scrub(item, depth + 1) for item in sequence]
    return value


def privacy_guard(_logger: WrappedLogger, _method: str, event_dict: EventDict) -> EventDict:
    for key in list(event_dict):
        if key == "event":
            event_dict[key] = _scrub(event_dict[key])
        elif key.lower() in FORBIDDEN_KEYS:
            event_dict[key] = REDACTED
        else:
            event_dict[key] = _scrub(event_dict[key])
    return event_dict


def parse_level(value: str | None) -> int:
    """`LOG_LEVEL=INFO` or a RUST_LOG-like `info,hyper=warn`: the bare directive wins."""
    if not value:
        return stdlib_logging.INFO
    for directive in value.split(","):
        directive = directive.strip().lower()
        if directive and "=" not in directive and directive in _LEVELS:
            return _LEVELS[directive]
    return stdlib_logging.INFO


def configure_logging(service: str, environ: Mapping[str, str] | None = None) -> None:
    env = os.environ if environ is None else environ
    level = parse_level(env.get("LOG_LEVEL") or env.get("RUST_LOG"))
    as_json = env.get("HOMEDECK_LOG_FORMAT", "json").lower() != "plain"

    def bind_service(_: WrappedLogger, __: str, event_dict: EventDict) -> EventDict:
        event_dict.setdefault("service", service)
        return event_dict

    shared: list[Processor] = [
        structlog.contextvars.merge_contextvars,
        structlog.stdlib.add_log_level,
        structlog.stdlib.add_logger_name,
        structlog.processors.TimeStamper(fmt="iso", utc=True),
        bind_service,
    ]
    renderer: Processor = (
        structlog.processors.JSONRenderer() if as_json else structlog.dev.ConsoleRenderer()
    )
    structlog.configure(
        processors=[
            *shared,
            privacy_guard,
            structlog.stdlib.ProcessorFormatter.wrap_for_formatter,
        ],
        logger_factory=structlog.stdlib.LoggerFactory(),
        wrapper_class=structlog.stdlib.BoundLogger,
        cache_logger_on_first_use=True,
    )
    formatter = structlog.stdlib.ProcessorFormatter(
        foreign_pre_chain=shared,
        processors=[
            structlog.stdlib.ProcessorFormatter.remove_processors_meta,
            structlog.processors.format_exc_info,
            privacy_guard,
            renderer,
        ],
    )
    handler = stdlib_logging.StreamHandler(sys.stdout)
    handler.setFormatter(formatter)
    root = stdlib_logging.getLogger()
    root.handlers[:] = [handler]
    root.setLevel(level)
    for name in _NOISY:
        stdlib_logging.getLogger(name).setLevel(max(level, stdlib_logging.WARNING))


def get_logger(name: str | None = None) -> structlog.stdlib.BoundLogger:
    return cast("structlog.stdlib.BoundLogger", structlog.get_logger(name))


def bind_context(**values: object) -> None:
    structlog.contextvars.bind_contextvars(**values)


def clear_context() -> None:
    structlog.contextvars.clear_contextvars()
