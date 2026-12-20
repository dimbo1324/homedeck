"""The GPU lock (spec F-TR-6): one heavy model on the 4 GB card at a time.

An entry `gpu` in the KV bucket `locks`. Taking it is a `create`, which fails when the key
exists; holding it is renewing the entry before the bucket's age limit (`subjects.LOCK_TTL`)
expires it; releasing it is a delete. A holder that dies stops renewing and the entry ages out,
so a crash never wedges the GPU for longer than the TTL.
"""

import asyncio
import contextlib
from types import TracebackType
from typing import Self

from nats.errors import Error as NatsError
from nats.js.errors import KeyNotFoundError, KeyWrongLastSequenceError
from nats.js.kv import KeyValue

from homedeck_common import subjects
from homedeck_common.bus import Bus
from homedeck_common.errors import BusError, GpuBusyError
from homedeck_common.logging import get_logger
from homedeck_common.shutdown import sleep_or_stop

RENEW_EVERY = 60.0
POLL_EVERY = 5.0

log = get_logger(__name__)


class GpuGuard:
    """A held lock. Leaving the `async with` block releases it; dropping it without release
    stops the renewal and the entry ages out on its own."""

    def __init__(self, store: KeyValue, holder: str, revision: int) -> None:
        self._store = store
        self._holder = holder
        self._value = holder.encode("utf-8")
        self._revision = revision
        self._stop = asyncio.Event()
        self._renewer: asyncio.Task[None] | None = asyncio.create_task(
            self._renew(), name="gpu-lock-renewer"
        )

    @property
    def holder(self) -> str:
        return self._holder

    @property
    def lost(self) -> bool:
        """Whether the renewal failed: the lock may belong to someone else now."""
        return self._renewer is not None and self._renewer.done() and not self._stop.is_set()

    async def _renew(self) -> None:
        while not await sleep_or_stop(self._stop, RENEW_EVERY):
            try:
                self._revision = await self._store.update(
                    subjects.GPU_LOCK_KEY, self._value, last=self._revision
                )
            except (NatsError, OSError, TimeoutError) as error:
                log.error(  # noqa: TRY400
                    "lost the GPU lock while holding it",
                    holder=self._holder,
                    error_type=type(error).__name__,
                )
                return

    async def release(self) -> None:
        self._stop.set()
        renewer, self._renewer = self._renewer, None
        if renewer is not None:
            with contextlib.suppress(asyncio.CancelledError):
                await renewer
        try:
            await self._store.delete(subjects.GPU_LOCK_KEY)
        except (NatsError, OSError, TimeoutError) as error:
            log.warning(
                "could not release the GPU lock; it will age out",
                holder=self._holder,
                error_type=type(error).__name__,
            )
        else:
            log.debug("GPU lock released", holder=self._holder)

    async def __aenter__(self) -> Self:
        return self

    async def __aexit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        await self.release()


async def _store(bus: Bus) -> KeyValue:
    try:
        return await bus.jetstream.key_value(subjects.LOCKS_BUCKET)
    except (NatsError, OSError, TimeoutError) as error:
        raise BusError(f"locks bucket unavailable: {type(error).__name__}") from error


async def try_acquire(bus: Bus, holder: str) -> GpuGuard:
    """Takes the lock once, or raises `GpuBusyError` naming who holds it."""
    store = await _store(bus)
    try:
        revision = await store.create(subjects.GPU_LOCK_KEY, holder.encode("utf-8"))
    except KeyWrongLastSequenceError:
        current = "unknown"
        with contextlib.suppress(KeyNotFoundError, NatsError, OSError, TimeoutError):
            entry = await store.get(subjects.GPU_LOCK_KEY)
            if entry.value is not None:
                current = entry.value.decode("utf-8", errors="replace")
        raise GpuBusyError(current) from None
    except (NatsError, OSError, TimeoutError) as error:
        raise BusError(f"GPU lock unavailable: {type(error).__name__}") from error
    log.debug("GPU lock taken", holder=holder)
    return GpuGuard(store, holder, revision)


async def acquire(bus: Bus, holder: str, stop: asyncio.Event) -> GpuGuard:
    """Waits for the lock until `stop` is set."""
    while True:
        try:
            return await try_acquire(bus, holder)
        except GpuBusyError:
            pass
        if await sleep_or_stop(stop, POLL_EVERY):
            raise BusError("cancelled while waiting for the GPU")
