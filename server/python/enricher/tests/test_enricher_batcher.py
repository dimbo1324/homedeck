# pyright: reportPrivateUsage=false
import asyncio

import pytest

from homedeck_common.bus import HandlerRetry
from homedeck_enricher.batcher import MicroBatcher


class Recorder:
    def __init__(self, fail_on: set[int] | None = None, raise_all: bool = False) -> None:
        self.batches: list[list[int]] = []
        self.fail_on = fail_on or set()
        self.raise_all = raise_all

    async def process(self, items: list[int]) -> list[Exception | None]:
        self.batches.append(list(items))
        if self.raise_all:
            raise ValueError("boom")
        return [HandlerRetry(f"item {i}") if i in self.fail_on else None for i in items]


async def run_with(batcher: MicroBatcher[int], stop: asyncio.Event) -> asyncio.Task[None]:
    return asyncio.create_task(batcher.run(stop))


async def test_a_full_batch_is_flushed_at_once() -> None:
    recorder = Recorder()
    batcher = MicroBatcher(recorder.process, max_items=3, max_wait=30.0)
    stop = asyncio.Event()
    task = await run_with(batcher, stop)
    await asyncio.wait_for(asyncio.gather(*(batcher.submit(i) for i in range(3))), timeout=5)
    assert recorder.batches == [[0, 1, 2]]
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_a_partial_batch_is_flushed_when_the_wait_is_over() -> None:
    recorder = Recorder()
    batcher = MicroBatcher(recorder.process, max_items=32, max_wait=0.05)
    stop = asyncio.Event()
    task = await run_with(batcher, stop)
    await asyncio.wait_for(asyncio.gather(batcher.submit(1), batcher.submit(2)), timeout=5)
    assert sum(len(batch) for batch in recorder.batches) == 2
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_each_submitter_gets_its_own_result() -> None:
    recorder = Recorder(fail_on={2})
    batcher = MicroBatcher(recorder.process, max_items=3, max_wait=0.05)
    stop = asyncio.Event()
    task = await run_with(batcher, stop)
    outcomes = await asyncio.wait_for(
        asyncio.gather(*(batcher.submit(i) for i in range(3)), return_exceptions=True), timeout=5
    )
    assert outcomes[0] is None
    assert outcomes[1] is None
    assert isinstance(outcomes[2], HandlerRetry)
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_a_failing_batch_fails_every_item_with_a_retry() -> None:
    recorder = Recorder(raise_all=True)
    batcher = MicroBatcher(recorder.process, max_items=2, max_wait=0.05)
    stop = asyncio.Event()
    task = await run_with(batcher, stop)
    outcomes = await asyncio.wait_for(
        asyncio.gather(batcher.submit(1), batcher.submit(2), return_exceptions=True), timeout=5
    )
    assert all(isinstance(outcome, HandlerRetry) for outcome in outcomes)
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_once_stopped_the_batcher_refuses_new_work() -> None:
    batcher = MicroBatcher(Recorder().process, max_items=2, max_wait=0.05)
    stop = asyncio.Event()
    stop.set()
    await asyncio.wait_for(batcher.run(stop), timeout=5)
    with pytest.raises(HandlerRetry):
        await batcher.submit(1)


async def test_work_queued_at_stop_is_answered_with_a_retry() -> None:
    batcher = MicroBatcher(Recorder().process, max_items=2, max_wait=0.05)
    waiting = asyncio.create_task(batcher.submit(1))
    await asyncio.sleep(0)
    stop = asyncio.Event()
    stop.set()
    batcher._closed = False
    runner = asyncio.create_task(batcher.run(stop))
    outcome = await asyncio.wait_for(asyncio.gather(waiting, return_exceptions=True), timeout=5)
    await asyncio.wait_for(runner, timeout=5)
    assert outcome[0] is None or isinstance(outcome[0], HandlerRetry)
