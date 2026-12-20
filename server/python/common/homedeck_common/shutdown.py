"""Graceful stop (`shutdown.rs`): on SIGTERM or Ctrl-C every service finishes the work in hand
within `GRACE` and exits. Docker's `stop_grace_period` is set above it."""

import asyncio
import contextlib
import signal
from collections.abc import Coroutine
from typing import Any, Final

from homedeck_common.logging import get_logger

GRACE: Final = 20.0

log = get_logger(__name__)


def install_signal_handlers(stop: asyncio.Event) -> None:
    """Sets `stop` on the first SIGTERM or SIGINT."""
    loop = asyncio.get_running_loop()

    def request_stop(received: str) -> None:
        if not stop.is_set():
            log.info("shutdown requested", signal=received)
            stop.set()

    for sig in (signal.SIGTERM, signal.SIGINT):
        try:
            loop.add_signal_handler(sig, request_stop, sig.name)
        except NotImplementedError:
            name = sig.name
            signal.signal(
                sig, lambda _num, _frame, n=name: loop.call_soon_threadsafe(request_stop, n)
            )


async def sleep_or_stop(stop: asyncio.Event, seconds: float) -> bool:
    """Sleeps up to `seconds`; returns `True` when `stop` was set meanwhile."""
    with contextlib.suppress(TimeoutError):
        await asyncio.wait_for(stop.wait(), timeout=seconds)
    return stop.is_set()


async def run_until_stopped(
    stop: asyncio.Event,
    tasks: dict[str, Coroutine[Any, Any, object]],
    grace: float = GRACE,
) -> int:
    """Runs named long-lived coroutines until `stop` is set or one of them ends.

    A task that ends on its own (it should not) or fails stops the others and makes the exit
    code non-zero, so the container's restart policy takes over. After `stop` each task has
    `grace` seconds to finish; stragglers are cancelled.
    """
    running = {name: asyncio.create_task(coro, name=name) for name, coro in tasks.items()}
    waiter = asyncio.create_task(stop.wait(), name="stop-waiter")
    exit_code = 0
    try:
        await asyncio.wait([waiter, *running.values()], return_when=asyncio.FIRST_COMPLETED)
        for name, task in running.items():
            if not task.done():
                continue
            error = None if task.cancelled() else task.exception()
            if error is not None:
                log.error("task failed", task=name, error_type=type(error).__name__, exc_info=error)
                exit_code = 1
            elif not stop.is_set():
                log.error("task ended unexpectedly", task=name)
                exit_code = 1
        stop.set()
        pending = [task for task in running.values() if not task.done()]
        if pending:
            _, still_running = await asyncio.wait(pending, timeout=grace)
            for task in still_running:
                log.warning("task did not stop within the grace period", task=task.get_name())
                task.cancel()
            if still_running:
                await asyncio.gather(*still_running, return_exceptions=True)
    finally:
        waiter.cancel()
        for task in running.values():
            if not task.done():
                task.cancel()
    return exit_code
