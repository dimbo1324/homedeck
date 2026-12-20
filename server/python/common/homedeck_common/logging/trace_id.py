"""One id for everything that follows from one cause (`trace_id.rs`). It is made where work
begins (a request, a scheduled job, a pass over the archive), travels in a header of every
event and request, and is on every log line written meanwhile, in whichever service."""

import re
from collections.abc import Generator
from contextlib import contextmanager
from contextvars import ContextVar
from typing import Final

from ulid import ULID

EVENT_HEADER: Final = "Homedeck-Trace"
HTTP_HEADER: Final = "X-Homedeck-Trace"
MAX_LEN: Final = 64

_VALID = re.compile(r"[A-Za-z0-9_-]{1,64}")
_TRACE: ContextVar[str | None] = ContextVar("homedeck_trace", default=None)


def new_id() -> str:
    return str(ULID())


def current() -> str | None:
    """The trace the current task works for."""
    return _TRACE.get()


def current_or_new() -> str:
    """The current trace, or a new one where work begins."""
    return _TRACE.get() or new_id()


def accept(received: str | None) -> str:
    """A trace id received from outside: anything that does not look like one is replaced,
    so a header cannot smuggle text into the logs."""
    if received is not None and _VALID.fullmatch(received) is not None:
        return received
    return new_id()


@contextmanager
def scope(trace: str) -> Generator[str]:
    """Runs the block under `trace`; it holds across awaits and for the tasks started inside."""
    token = _TRACE.set(trace)
    try:
        yield trace
    finally:
        _TRACE.reset(token)
