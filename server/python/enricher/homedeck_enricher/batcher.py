"""Collects work from many concurrent handlers into batches: up to `max_items` or until
`max_wait` seconds after the first one. Each submitter waits for its own item's result, so a
consumer still acknowledges a message only after its batch was written."""

import asyncio
from collections.abc import Awaitable, Callable

from homedeck_common.bus import HandlerRetry


class MicroBatcher[T]:
    def __init__(
        self,
        process: Callable[[list[T]], Awaitable[list[Exception | None]]],
        max_items: int = 32,
        max_wait: float = 2.0,
    ) -> None:
        self._process = process
        self._max_items = max_items
        self._max_wait = max_wait
        self._queue: asyncio.Queue[tuple[T, asyncio.Future[None]]] = asyncio.Queue()
        self._closed = False

    async def submit(self, item: T) -> None:
        if self._closed:
            raise HandlerRetry("the batcher is stopping")
        future: asyncio.Future[None] = asyncio.get_running_loop().create_future()
        await self._queue.put((item, future))
        await future

    async def _next(self, stop: asyncio.Event) -> tuple[T, asyncio.Future[None]] | None:
        while True:
            if stop.is_set() and self._queue.empty():
                return None
            try:
                return await asyncio.wait_for(self._queue.get(), timeout=0.5)
            except TimeoutError:
                continue

    async def run(self, stop: asyncio.Event) -> None:
        loop = asyncio.get_running_loop()
        try:
            while (first := await self._next(stop)) is not None:
                batch = [first]
                deadline = loop.time() + self._max_wait
                while len(batch) < self._max_items:
                    remaining = deadline - loop.time()
                    if remaining <= 0:
                        break
                    try:
                        batch.append(await asyncio.wait_for(self._queue.get(), timeout=remaining))
                    except TimeoutError:
                        break
                await self._flush(batch)
        finally:
            self._closed = True
            while not self._queue.empty():
                _, future = self._queue.get_nowait()
                if not future.done():
                    future.set_exception(HandlerRetry("the batcher stopped"))

    async def _flush(self, batch: list[tuple[T, asyncio.Future[None]]]) -> None:
        try:
            results = await self._process([item for item, _ in batch])
        except Exception as error:
            results = [HandlerRetry(f"batch failed: {type(error).__name__}")] * len(batch)
        for (_, future), result in zip(batch, results, strict=True):
            if future.done():
                continue
            if result is None:
                future.set_result(None)
            else:
                future.set_exception(result)
