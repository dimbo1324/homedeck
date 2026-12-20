# pyright: reportPrivateUsage=false
import asyncio
from types import SimpleNamespace
from typing import Any

import pytest

from homedeck_linker import limiter
from homedeck_linker.limiter import DomainLimiter


class Clock:
    def __init__(self) -> None:
        self.now = 1000.0
        self.sleeps: list[float] = []

    def time(self) -> float:
        return self.now

    async def sleep(self, seconds: float) -> None:
        self.sleeps.append(seconds)
        self.now += seconds


@pytest.fixture
def clock(monkeypatch: pytest.MonkeyPatch) -> Clock:
    fake = Clock()
    monkeypatch.setattr(
        limiter,
        "asyncio",
        SimpleNamespace(get_running_loop=lambda: fake, sleep=fake.sleep, Lock=asyncio.Lock),
    )
    return fake


async def test_the_first_request_to_a_host_does_not_wait(clock: Clock) -> None:
    await DomainLimiter(2.0).wait("a.example")
    assert clock.sleeps == []


async def test_the_second_request_waits_out_the_interval(clock: Clock) -> None:
    gate = DomainLimiter(2.0)
    await gate.wait("a.example")
    await gate.wait("a.example")
    assert clock.sleeps == [pytest.approx(2.0)]


async def test_a_request_after_the_interval_does_not_wait(clock: Clock) -> None:
    gate = DomainLimiter(2.0)
    await gate.wait("a.example")
    clock.now += 2.5
    await gate.wait("a.example")
    assert clock.sleeps == []


async def test_a_partly_elapsed_interval_waits_only_for_the_rest(clock: Clock) -> None:
    gate = DomainLimiter(2.0)
    await gate.wait("a.example")
    clock.now += 0.5
    await gate.wait("a.example")
    assert clock.sleeps == [pytest.approx(1.5)]


async def test_hosts_are_limited_independently(clock: Clock) -> None:
    gate = DomainLimiter(2.0)
    await gate.wait("a.example")
    await gate.wait("b.example")
    assert clock.sleeps == []


async def test_a_zero_interval_never_waits(clock: Clock) -> None:
    gate = DomainLimiter(0.0)
    for _ in range(5):
        await gate.wait("a.example")
    assert clock.sleeps == []


async def test_a_negative_interval_is_treated_as_zero(clock: Clock) -> None:
    gate = DomainLimiter(-3.0)
    await gate.wait("a.example")
    await gate.wait("a.example")
    assert clock.sleeps == []


async def test_concurrent_requests_to_one_host_are_spaced_one_interval_apart(clock: Clock) -> None:
    gate = DomainLimiter(2.0)
    await asyncio.gather(*(gate.wait("a.example") for _ in range(3)))
    assert clock.sleeps == [pytest.approx(2.0), pytest.approx(2.0)]
    assert clock.now == pytest.approx(1004.0)


async def test_old_entries_are_pruned_when_too_many_hosts_are_tracked(
    clock: Clock, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(limiter, "MAX_TRACKED", 3)
    gate = DomainLimiter(1.0)
    for number in range(4):
        await gate.wait(f"h{number}.example")
    clock.now += 10
    await gate.wait("fresh.example")
    tracked: Any = gate._next_at
    assert set(tracked) == {"fresh.example"}
