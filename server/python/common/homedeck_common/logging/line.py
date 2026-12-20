"""The line (`contracts/logging/log-line.schema.json`, `layer.rs`): every record, from structlog
or from a library, becomes one flat JSON object with the same keys in the same order, the
fields of the enclosing processes on the line itself so a search by `chat_id` or `trace`
needs no joining of lines."""

import json
import logging as stdlib_logging
import os
import sys
from datetime import UTC, datetime
from typing import Any, Final

from structlog.typing import EventDict, Processor, WrappedLogger

from homedeck_common.logging import processes, trace_id
from homedeck_common.logging.guard import guard, guard_value
from homedeck_common.logging.levels import TRACE

RESERVED: Final = frozenset(
    {"ts", "level", "service", "target", "msg", "trace", "process", "within"}
)
_ENDING: Final = frozenset({"outcome", "elapsed_ms", "error"})
_METHOD_LEVELS: Final = {
    "trace": TRACE,
    "debug": stdlib_logging.DEBUG,
    "info": stdlib_logging.INFO,
    "warn": stdlib_logging.WARNING,
    "warning": stdlib_logging.WARNING,
    "error": stdlib_logging.ERROR,
    "exception": stdlib_logging.ERROR,
    "critical": stdlib_logging.CRITICAL,
    "fatal": stdlib_logging.CRITICAL,
}


def level_name(levelno: int) -> str:
    if levelno >= stdlib_logging.ERROR:
        return "error"
    if levelno >= stdlib_logging.WARNING:
        return "warn"
    if levelno >= stdlib_logging.INFO:
        return "info"
    return "debug" if levelno >= stdlib_logging.DEBUG else "trace"


def timestamp() -> str:
    return datetime.now(UTC).isoformat(timespec="microseconds").replace("+00:00", "Z")


def _exception_fields(exc_info: object) -> dict[str, str]:
    """What an exception may say: its class and message, and where it was raised. The
    traceback is left out: it quotes code and values."""
    if exc_info is True:
        exc_info = sys.exc_info()
    if isinstance(exc_info, BaseException):
        exc_info = (type(exc_info), exc_info, exc_info.__traceback__)
    if not isinstance(exc_info, tuple) or len(exc_info) != 3:  # pyright: ignore[reportUnknownArgumentType]
        return {}
    error = exc_info[1]  # pyright: ignore[reportUnknownVariableType]
    if not isinstance(error, BaseException):
        return {}
    reason = str(error)
    name = type(error).__name__
    fields = {"error": f"{name}: {reason}" if reason else name}
    traceback = error.__traceback__
    while traceback is not None and traceback.tb_next is not None:
        traceback = traceback.tb_next
    if traceback is not None:
        file = os.path.basename(traceback.tb_frame.f_code.co_filename)
        fields["location"] = f"{file}:{traceback.tb_lineno}"
    return fields


def shaper(service: str) -> Processor:
    """The processor that gives a record the shape of a log line."""

    def shape(_logger: WrappedLogger, method: str, event_dict: EventDict) -> EventDict:
        record = event_dict.pop("_record", None)
        event_dict.pop("_from_structlog", None)
        logger_name = event_dict.pop("logger", "")
        levelno = (
            record.levelno if isinstance(record, stdlib_logging.LogRecord) else None
        ) or _METHOD_LEVELS.get(method, stdlib_logging.INFO)
        target = record.name if isinstance(record, stdlib_logging.LogRecord) else logger_name
        ended: dict[str, Any] = getattr(record, processes.EXTRA_ATTRIBUTE, None) or {}
        exc_info = event_dict.pop("exc_info", None) or getattr(record, "exc_info", None)

        line: dict[str, Any] = {
            "ts": timestamp(),
            "level": level_name(levelno),
            "service": service,
            "target": str(target),
            "msg": guard_value(str(event_dict.pop("event", ""))),
        }
        trace = trace_id.current()
        if trace is not None:
            line["trace"] = trace
        scope = processes.scope()
        if scope.process is not None:
            line["process"] = scope.process
            if scope.within is not None:
                line["within"] = scope.within
        for name, value in scope.fields.items():
            if name not in RESERVED and name not in _ENDING:
                line[name] = guard(name, value)
        own = {key: value for key, value in event_dict.items() if not key.startswith("_")}
        if exc_info:
            for name, value in _exception_fields(exc_info).items():
                own.setdefault(name, value)
        own.update(ended)
        for name, value in own.items():
            if name not in RESERVED:
                line[name] = guard(name, value)
        return line

    return shape


def json_renderer(_logger: WrappedLogger, _method: str, event_dict: EventDict) -> str:
    return json.dumps(event_dict, ensure_ascii=False, separators=(",", ":"), default=str)


def plain_renderer(_logger: WrappedLogger, _method: str, event_dict: EventDict) -> str:
    head = " ".join(str(event_dict.pop(key, "")) for key in ("ts", "level", "target", "msg"))
    rest = " ".join(f"{key}={value}" for key, value in event_dict.items() if key != "service")
    return f"{head} {rest}".rstrip()
