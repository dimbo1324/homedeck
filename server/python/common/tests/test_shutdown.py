# pyright: reportPrivateImportUsage=false
import asyncio
import signal
from typing import Any

import pytest
from common_helpers import NOW

from homedeck_common import heartbeat, shutdown
from homedeck_common.errors import CommonError
from homedeck_common.shutdown import run_until_stopped, sleep_or_stop


class TestSleepOrStop:
    async def test_it_sleeps_the_whole_time_when_not_stopped(self) -> None:
        loop = asyncio.get_running_loop()
        started = loop.time()
        assert await sleep_or_stop(asyncio.Event(), 0.05) is False
        assert loop.time() - started >= 0.04

    async def test_it_wakes_at_once_when_stopped(self) -> None:
        stop = asyncio.Event()
        loop = asyncio.get_running_loop()
        loop.call_later(0.01, stop.set)
        started = loop.time()
        assert await sleep_or_stop(stop, 5) is True
        assert loop.time() - started < 2

    async def test_an_already_set_event_returns_immediately(self) -> None:
        stop = asyncio.Event()
        stop.set()
        assert await sleep_or_stop(stop, 5) is True


class TestRunUntilStopped:
    async def test_tasks_end_cleanly_after_stop(self) -> None:
        stop = asyncio.Event()
        finished: list[str] = []

        async def worker(name: str) -> None:
            await stop.wait()
            finished.append(name)

        asyncio.get_running_loop().call_later(0.02, stop.set)
        code = await run_until_stopped(stop, {"a": worker("a"), "b": worker("b")})
        assert code == 0
        assert sorted(finished) == ["a", "b"]

    async def test_a_failing_task_stops_the_others_and_gives_a_non_zero_code(self) -> None:
        stop = asyncio.Event()
        other_stopped = False

        async def bad() -> None:
            raise RuntimeError("boom")

        async def good() -> None:
            nonlocal other_stopped
            await stop.wait()
            other_stopped = True

        code = await run_until_stopped(stop, {"bad": bad(), "good": good()})
        assert code == 1
        assert other_stopped
        assert stop.is_set()

    async def test_a_task_that_returns_on_its_own_is_a_failure(self) -> None:
        stop = asyncio.Event()

        async def quits() -> None:
            return None

        assert await run_until_stopped(stop, {"quits": quits()}) == 1

    async def test_a_straggler_is_cancelled_after_the_grace_period(self) -> None:
        stop = asyncio.Event()
        cancelled = False

        async def stubborn() -> None:
            nonlocal cancelled
            try:
                await asyncio.sleep(30)
            except asyncio.CancelledError:
                cancelled = True
                raise

        asyncio.get_running_loop().call_later(0.01, stop.set)
        code = await run_until_stopped(stop, {"stubborn": stubborn()}, grace=0.05)
        assert cancelled
        assert code == 0

    async def test_grace_is_twenty_seconds(self) -> None:
        assert shutdown.GRACE == 20.0


class TestSignals:
    async def test_the_loop_handler_sets_the_event_once(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        registered: dict[Any, Any] = {}
        loop = asyncio.get_running_loop()

        def add_signal_handler(sig: Any, callback: Any, *args: Any) -> None:
            registered[sig] = (callback, args)

        monkeypatch.setattr(loop, "add_signal_handler", add_signal_handler, raising=False)
        stop = asyncio.Event()
        shutdown.install_signal_handlers(stop)
        assert set(registered) == {signal.SIGTERM, signal.SIGINT}
        callback, args = registered[signal.SIGTERM]
        callback(*args)
        assert stop.is_set()
        callback(*args)

    async def test_without_loop_support_it_falls_back_to_signal_signal(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        loop = asyncio.get_running_loop()
        handlers: dict[Any, Any] = {}

        def unsupported(*args: Any) -> None:
            raise NotImplementedError

        monkeypatch.setattr(loop, "add_signal_handler", unsupported, raising=False)
        monkeypatch.setattr(shutdown.signal, "signal", handlers.__setitem__)
        stop = asyncio.Event()
        shutdown.install_signal_handlers(stop)
        assert set(handlers) == {signal.SIGTERM, signal.SIGINT}
        handlers[signal.SIGINT](signal.SIGINT, None)
        await asyncio.sleep(0.01)
        assert stop.is_set()


class FakeSink:
    def __init__(self) -> None:
        self.beats: list[str] = []
        self.error: Exception | None = None

    async def beat(self, service: str) -> None:
        self.beats.append(service)
        if self.error:
            raise self.error


class TestHeartbeat:
    def test_intervals_match_the_rust_constants(self) -> None:
        assert (heartbeat.INTERVAL, heartbeat.SLEEP_GAP, heartbeat.DOWN_AFTER) == (
            30.0,
            120.0,
            180.0,
        )

    async def test_it_beats_at_once_and_then_every_interval(self) -> None:
        sink, stop = FakeSink(), asyncio.Event()
        task = asyncio.create_task(heartbeat.run(sink, "bot", stop, interval=0.01))
        await asyncio.sleep(0.08)
        stop.set()
        await asyncio.wait_for(task, 1)
        assert len(sink.beats) >= 3
        assert set(sink.beats) == {"bot"}

    async def test_a_stopped_event_means_no_beat(self) -> None:
        sink, stop = FakeSink(), asyncio.Event()
        stop.set()
        await heartbeat.run(sink, "bot", stop, interval=0.01)
        assert sink.beats == []

    @pytest.mark.parametrize(
        "error", [CommonError("x"), OSError(), TimeoutError(), ValueError("v")]
    )
    async def test_a_failed_beat_is_survived(self, error: Exception) -> None:
        sink, stop = FakeSink(), asyncio.Event()
        sink.error = error
        task = asyncio.create_task(heartbeat.run(sink, "bot", stop, interval=0.01))
        await asyncio.sleep(0.05)
        assert not task.done()
        stop.set()
        await asyncio.wait_for(task, 1)
        assert len(sink.beats) >= 2

    async def test_the_bus_sink_publishes_to_the_services_subject(self) -> None:
        published: list[Any] = []

        class Bus:
            async def publish_core(self, subject: str, payload: Any) -> None:
                published.append((subject, payload))

        sink = heartbeat.BusHeartbeat(Bus(), "1.2.3")  # pyright: ignore[reportArgumentType]
        await sink.beat("linker")
        subject, payload = published[0]
        assert subject == "evt.heartbeat.linker"
        assert (payload.service, payload.version) == ("linker", "1.2.3")
        assert payload.at.tzinfo is not None
        assert payload.at.year >= NOW.year
