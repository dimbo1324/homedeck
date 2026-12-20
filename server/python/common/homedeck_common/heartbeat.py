"""Every service says it is alive every 30 s (spec F-SCH-2). The gaps between heartbeats are
how the control API tells a sleep, a hibernation or a power-off from a quiet night."""

import asyncio
from typing import Final, Protocol

from homedeck_common import subjects
from homedeck_common.bus import Bus
from homedeck_common.errors import CommonError
from homedeck_common.events import Heartbeat, utc_now
from homedeck_common.logging import get_logger
from homedeck_common.shutdown import sleep_or_stop

INTERVAL: Final = 30.0
SLEEP_GAP: Final = 120.0
DOWN_AFTER: Final = 180.0

log = get_logger(__name__)


class HeartbeatSink(Protocol):
    async def beat(self, service: str) -> None: ...


class BusHeartbeat:
    """A heartbeat sent over the bus, for a service without a database (the linker)."""

    def __init__(self, bus: Bus, version: str) -> None:
        self._bus = bus
        self._version = version

    async def beat(self, service: str) -> None:
        beat = Heartbeat(service=service, at=utc_now(), version=self._version)
        await self._bus.publish_core(subjects.heartbeat(service), beat)


async def run(
    sink: HeartbeatSink, service: str, stop: asyncio.Event, interval: float = INTERVAL
) -> None:
    """Beats until `stop` is set. A failed beat is logged and retried on the next tick: a
    database restart must not take the service down with it."""
    while not stop.is_set():
        try:
            await sink.beat(service)
        except (CommonError, OSError, TimeoutError) as error:
            log.warning("heartbeat failed", error_type=type(error).__name__)
        except Exception as error:
            log.warning("heartbeat failed", error_type=type(error).__name__)
        if await sleep_or_stop(stop, interval):
            return
