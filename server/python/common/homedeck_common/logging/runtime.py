"""Installing the logger and following `[logging]` while the service runs (`mod.rs`):
`service()` is the whole of a service's `main`; `configure_logging()` is its first half."""

import asyncio
import logging as stdlib_logging
import os
import sys
from collections.abc import Awaitable, Callable, Mapping
from pathlib import Path
from typing import Final, TextIO, cast

import structlog

from homedeck_common.logging import levels, processes
from homedeck_common.logging.guard import describe_error
from homedeck_common.logging.levels import LoggingConfig
from homedeck_common.logging.line import json_renderer, plain_renderer, shaper
from homedeck_common.settings import DataPaths

RELOAD_EVERY: Final = 15.0
TARGET: Final = "homedeck_common.logging"

_state: "_State | None" = None
_follower: asyncio.Task[None] | None = None


class _State:
    def __init__(self, service: str, server_toml: Path, pin: str | None) -> None:
        self.service = service
        self.server_toml = server_toml
        self.pin = pin
        self.applied = LoggingConfig()
        self.touched: set[str] = set()

    def apply(self, config: LoggingConfig) -> None:
        wanted = config.levels_for(self.service, self.pin)
        for name in self.touched - wanted.keys():
            stdlib_logging.getLogger(name).setLevel(stdlib_logging.NOTSET)
        for name, level in wanted.items():
            stdlib_logging.getLogger(name).setLevel(level)
        self.touched = set(wanted) - {""}
        processes.set_starts(config.starts)
        self.applied = config

    def level_name(self) -> str:
        root = stdlib_logging.getLogger().level
        return next((name for name, value in levels.FILE_LEVELS.items() if value == root), "info")


def _log() -> structlog.stdlib.BoundLogger:
    return cast("structlog.stdlib.BoundLogger", structlog.get_logger(TARGET))


def _warn_unknown(config: LoggingConfig) -> None:
    unknown = config.unknown_areas()
    if unknown:
        _log().warning("unknown log areas are ignored", areas=", ".join(unknown))


def configure_logging(
    service: str, environ: Mapping[str, str] | None = None, *, stream: TextIO | None = None
) -> None:
    """JSON lines on standard output, in the shape of `log-line.schema.json`; standard-library
    records take the same road. The levels come from `[logging]` of `server.toml`, and are
    followed while a loop runs; `LOG_LEVEL` (or `RUST_LOG`) pins them instead."""
    global _state  # noqa: PLW0603
    env = os.environ if environ is None else environ
    pin = (env.get("LOG_LEVEL") or env.get("RUST_LOG") or "").strip() or None
    as_json = env.get("HOMEDECK_LOG_FORMAT", "json").lower() != "plain"

    structlog.configure(
        processors=[
            structlog.stdlib.filter_by_level,
            structlog.contextvars.merge_contextvars,
            structlog.stdlib.ProcessorFormatter.wrap_for_formatter,
        ],
        logger_factory=structlog.stdlib.LoggerFactory(),
        wrapper_class=structlog.stdlib.BoundLogger,
        cache_logger_on_first_use=False,
    )
    formatter = structlog.stdlib.ProcessorFormatter(
        processors=[shaper(service), json_renderer if as_json else plain_renderer],
    )
    handler = stdlib_logging.StreamHandler(stream or sys.stdout)
    handler.setFormatter(formatter)
    root = stdlib_logging.getLogger()
    root.handlers[:] = [handler]

    stop_following()
    state = _State(service, DataPaths.from_env(env).server_toml(), pin)
    _state = state
    state.apply(levels.read(state.server_toml) or LoggingConfig())
    _warn_unknown(state.applied)
    if pin is None:
        _start_following()


def _start_following() -> None:
    global _follower  # noqa: PLW0603
    try:
        loop = asyncio.get_running_loop()
    except RuntimeError:
        return
    _follower = loop.create_task(follow(), name="log-settings")


def stop_following() -> None:
    global _follower  # noqa: PLW0603
    if _follower is not None:
        _follower.cancel()
        _follower = None


def refresh() -> bool:
    """Applies a changed `[logging]` section. A file that does not parse changes nothing:
    the last good settings stay. Returns whether something was applied."""
    state = _state
    if state is None or state.pin is not None:
        return False
    wanted = levels.read(state.server_toml)
    if wanted is None or wanted == state.applied:
        return False
    state.apply(wanted)
    _log().info("log settings applied", log_level=wanted.level)
    _warn_unknown(wanted)
    return True


async def follow(every: float = RELOAD_EVERY) -> None:
    """Looks at `server.toml` every `every` seconds for as long as the service lives."""
    while True:
        await asyncio.sleep(every)
        refresh()


def settings() -> LoggingConfig:
    """The `[logging]` settings in force."""
    return LoggingConfig() if _state is None else _state.applied


def is_pinned() -> bool:
    return _state is not None and _state.pin is not None


async def service(
    name: str,
    version: str,
    run: Callable[[], Awaitable[int]],
    environ: Mapping[str, str] | None = None,
    stream: TextIO | None = None,
) -> int:
    """Runs a service: logs from its first moment, follows the log settings while it works,
    and says how it ended. The whole of a service's `main` is
    `sys.exit(asyncio.run(service(SERVICE, __version__, run)))`."""
    configure_logging(name, environ, stream=stream)
    state = _state
    _log().info(
        "starting",
        version=version,
        log_level=state.level_name() if state else "info",
        log_pinned=is_pinned(),
    )
    try:
        code = await run()
    except Exception as error:
        _log().error("stopped by an error", error=describe_error(error))
        raise
    finally:
        stop_following()
    if code == 0:
        _log().info("stopped")
    else:
        _log().error("stopped by an error", exit_code=code)
    return code
