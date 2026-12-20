"""A process: a piece of work with a name, a duration and an outcome (`process.rs`). Each
writes one line when it ends, whatever way it ends; `docs/logging.md` describes the idea.

    async with process("vision.job", sha256=digest):
        note("pages", 3)

The running processes live in a context variable, so what a line inherits holds across
awaits and per task: a task started inside a process sees it, a sibling does not.
"""

import inspect
import logging as stdlib_logging
import time
from contextvars import ContextVar
from dataclasses import dataclass, field
from types import TracebackType
from typing import Any, Final, Self

from homedeck_common.logging.guard import guard_value
from homedeck_common.logging.levels import FILE_LEVELS

OK: Final = "ok"
SKIPPED: Final = "skipped"
FAILED: Final = "failed"
RETRY: Final = "retry"
UNFINISHED: Final = "unfinished"
EXTRA_ATTRIBUTE: Final = "hd_fields"
_OUTCOMES_FROM_ERRORS: Final = frozenset({FAILED, RETRY})


@dataclass(slots=True)
class _Frame:
    name: str
    target: str
    fields: dict[str, Any]
    skipped: bool = False
    notes: dict[str, Any] = field(default_factory=dict[str, Any])


class _Disabled:
    """What `note` finds inside a process that is below the configured level."""


_DISABLED: Final = _Disabled()
_STACK: ContextVar[tuple[_Frame, ...]] = ContextVar("homedeck_processes", default=())
_NOTES: ContextVar[_Frame | _Disabled | None] = ContextVar("homedeck_notes", default=None)
_starts = False


def set_starts(enabled: bool) -> None:
    """Also a line when a process starts: what to turn on when one seems to hang."""
    global _starts  # noqa: PLW0603
    _starts = enabled


def note(name: str, value: Any) -> None:
    """Adds a field to the line the innermost running process ends with."""
    frame = _NOTES.get()
    if isinstance(frame, _Frame):
        frame.notes[name] = value


def skipped() -> None:
    """Says the innermost running process had nothing to do: `skipped`, not `ok`."""
    frame = _NOTES.get()
    if isinstance(frame, _Frame):
        frame.skipped = True


@dataclass(frozen=True, slots=True)
class Scope:
    process: str | None
    within: str | None
    fields: dict[str, Any]


def scope() -> Scope:
    """The processes around the line being written: the innermost, the ones outside it
    (outermost first), and the fields of all of them (the inner wins)."""
    stack = _STACK.get()
    if not stack:
        return Scope(None, None, {})
    fields: dict[str, Any] = {}
    for frame in stack:
        fields.update(frame.fields)
    outer = " > ".join(frame.name for frame in stack[:-1])
    return Scope(stack[-1].name, outer or None, fields)


def _caller_module(depth: int) -> str:
    frame = inspect.currentframe()
    for _ in range(depth):
        frame = None if frame is None else frame.f_back
    name = "" if frame is None else frame.f_globals.get("__name__", "")
    return name if isinstance(name, str) else ""


def classify(error: BaseException | None) -> tuple[str, str | None]:
    """The outcome a block ended with, and its reason. An exception may say how it counts
    with a `log_outcome` attribute (`retry`, `failed`)."""
    if error is None:
        return OK, None
    if not isinstance(error, Exception):
        return UNFINISHED, None
    declared = getattr(error, "log_outcome", FAILED)
    outcome = declared if declared in _OUTCOMES_FROM_ERRORS else FAILED
    reason = str(error)
    name = type(error).__name__
    return outcome, f"{name}: {reason}" if reason else name


class process:  # noqa: N801
    """A named piece of work, an `async with` or a `with` block. The level is who would ask
    about it: `info` for what the owner would, `debug` for the steps inside, `trace` for each
    item of a step. Below the configured level it writes nothing."""

    __slots__ = ("_enabled", "_frame", "_level", "_notes", "_stack", "_started")

    def __init__(self, name: str, *, level: str = "info", **fields: Any) -> None:
        if level not in FILE_LEVELS or level == "off":
            raise ValueError(f"unknown process level: {level}")
        self._level = FILE_LEVELS[level]
        target = _caller_module(2)
        self._enabled = stdlib_logging.getLogger(target).isEnabledFor(self._level)
        self._frame = _Frame(name, target, fields) if self._enabled else None
        self._started = 0.0
        self._stack: tuple[_Frame, ...] = ()
        self._notes: _Frame | _Disabled | None = None

    def __enter__(self) -> Self:
        self._notes = _NOTES.get()
        frame = self._frame
        if frame is None:
            _NOTES.set(_DISABLED)
            return self
        self._stack = _STACK.get()
        _STACK.set((*self._stack, frame))
        _NOTES.set(frame)
        self._started = time.monotonic()
        if _starts:
            self._write("started", {})
        return self

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        frame = self._frame
        if frame is not None:
            outcome, reason = classify(exc)
            if outcome == OK and frame.skipped:
                outcome = SKIPPED
            frame.fields.update(frame.notes)
            ended: dict[str, Any] = {
                "outcome": outcome,
                "elapsed_ms": int((time.monotonic() - self._started) * 1000),
            }
            if reason is not None:
                ended["error"] = reason
            self._write("finished", ended)
            _STACK.set(self._stack)
        _NOTES.set(self._notes)

    async def __aenter__(self) -> Self:
        return self.__enter__()

    async def __aexit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        self.__exit__(exc_type, exc, traceback)

    def _write(self, msg: str, own: dict[str, Any]) -> None:
        frame = self._frame
        if frame is None:
            return
        stdlib_logging.getLogger(frame.target).log(
            self._level, msg, extra={EXTRA_ATTRIBUTE: guard_value(own)}
        )
