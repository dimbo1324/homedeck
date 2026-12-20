"""One request per host per `per_domain_interval_s`."""

import asyncio
from collections import defaultdict

MAX_TRACKED = 2048


class DomainLimiter:
    def __init__(self, interval_s: float) -> None:
        self._interval = max(interval_s, 0.0)
        self._locks: defaultdict[str, asyncio.Lock] = defaultdict(asyncio.Lock)
        self._next_at: dict[str, float] = {}

    async def wait(self, host: str) -> None:
        """Returns when a request to `host` may go out, and books the next slot."""
        if self._interval == 0.0:
            return
        loop = asyncio.get_running_loop()
        async with self._locks[host]:
            pause = self._next_at.get(host, 0.0) - loop.time()
            if pause > 0:
                await asyncio.sleep(pause)
            self._next_at[host] = loop.time() + self._interval
        self._prune(loop.time())

    def _prune(self, now: float) -> None:
        if len(self._next_at) <= MAX_TRACKED:
            return
        for host in [host for host, at in self._next_at.items() if at < now]:
            del self._next_at[host]
            lock = self._locks.get(host)
            if lock is not None and not lock.locked():
                del self._locks[host]
