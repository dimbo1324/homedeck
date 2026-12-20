"""`robots.txt`, fetched through the same guarded fetcher and cached per origin.

A missing file (any 4xx) allows everything. A file that cannot be fetched at all (5xx, a
timeout) also allows, but is remembered only briefly: the owner's decision is that an absent
robots file is no reason to refuse a page someone linked.
"""

import asyncio
import time
from urllib.parse import urlsplit
from urllib.robotparser import RobotFileParser

from homedeck_linker import ROBOTS_TOKEN
from homedeck_linker.errors import Blocked, FetchProblem, Skipped
from homedeck_linker.fetcher import SafeFetcher

TTL_S = 3600.0
FAILURE_TTL_S = 300.0
MAX_ENTRIES = 512
MAX_BYTES = 512 * 1024
MAX_REDIRECTS = 3


class Robots:
    def __init__(self, fetcher: SafeFetcher) -> None:
        self._fetcher = fetcher
        self._cache: dict[str, tuple[float, RobotFileParser | None]] = {}
        self._locks: dict[str, asyncio.Lock] = {}

    async def check(self, url: str) -> None:
        """Raises `Skipped` when `robots.txt` forbids `url` to us; `Blocked` propagates."""
        parts = urlsplit(url)
        origin = f"{parts.scheme}://{parts.netloc}"
        parser = await self._parser(origin)
        if parser is not None and not parser.can_fetch(ROBOTS_TOKEN, url):
            raise Skipped("robots.txt does not allow this page")

    async def _parser(self, origin: str) -> RobotFileParser | None:
        now = time.monotonic()
        cached = self._cache.get(origin)
        if cached is not None and cached[0] > now:
            return cached[1]
        lock = self._locks.setdefault(origin, asyncio.Lock())
        async with lock:
            cached = self._cache.get(origin)
            if cached is not None and cached[0] > time.monotonic():
                return cached[1]
            parser, ttl = await self._load(origin)
            if len(self._cache) >= MAX_ENTRIES:
                self._cache.clear()
                self._locks.clear()
            self._cache[origin] = (time.monotonic() + ttl, parser)
            return parser

    async def _load(self, origin: str) -> tuple[RobotFileParser | None, float]:
        try:
            response = await self._fetcher.get_following(
                f"{origin}/robots.txt", max_redirects=MAX_REDIRECTS, max_bytes=MAX_BYTES
            )
        except Blocked:
            raise
        except FetchProblem:
            return None, FAILURE_TTL_S
        if response.status >= 500:
            return None, FAILURE_TTL_S
        if response.status != 200:
            return None, TTL_S
        parser = RobotFileParser()
        parser.parse(response.body.decode("utf-8", errors="replace").splitlines())
        return parser, TTL_S
