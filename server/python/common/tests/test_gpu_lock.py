import asyncio
from types import SimpleNamespace
from typing import Any

import pytest
from common_helpers import FakeBus
from nats.errors import Error as NatsError
from nats.js.errors import KeyNotFoundError, KeyWrongLastSequenceError

from homedeck_common import gpu_lock, subjects
from homedeck_common.errors import BusError, GpuBusyError


class FakeKV:
    def __init__(self) -> None:
        self.entries: dict[str, tuple[bytes, int]] = {}
        self.revision = 0
        self.updates: list[tuple[str, bytes, int]] = []
        self.update_error: Exception | None = None
        self.delete_error: Exception | None = None
        self.create_error: Exception | None = None
        self.deleted: list[str] = []

    async def create(self, key: str, value: bytes) -> int:
        if self.create_error is not None:
            raise self.create_error
        if key in self.entries:
            raise KeyWrongLastSequenceError()
        self.revision += 1
        self.entries[key] = (value, self.revision)
        return self.revision

    async def get(self, key: str) -> Any:
        if key not in self.entries:
            raise KeyNotFoundError()
        return SimpleNamespace(value=self.entries[key][0])

    async def update(self, key: str, value: bytes, last: int) -> int:
        if self.update_error is not None:
            raise self.update_error
        self.updates.append((key, value, last))
        if self.entries.get(key, (b"", -1))[1] != last:
            raise KeyWrongLastSequenceError()
        self.revision += 1
        self.entries[key] = (value, self.revision)
        return self.revision

    async def delete(self, key: str) -> None:
        if self.delete_error is not None:
            raise self.delete_error
        self.deleted.append(key)
        self.entries.pop(key, None)


class FakeJS:
    def __init__(self, kv: FakeKV | None) -> None:
        self.kv = kv

    async def key_value(self, bucket: str) -> FakeKV:
        assert bucket == subjects.LOCKS_BUCKET
        if self.kv is None:
            raise NatsError()
        return self.kv


def make_bus(kv: FakeKV | None) -> FakeBus:
    return FakeBus(FakeJS(kv))


async def test_taking_the_lock_writes_the_holder_under_the_gpu_key() -> None:
    kv = FakeKV()
    guard = await gpu_lock.try_acquire(make_bus(kv), "transcriber")  # pyright: ignore[reportArgumentType]
    assert kv.entries[subjects.GPU_LOCK_KEY][0] == b"transcriber"
    assert guard.holder == "transcriber"
    await guard.release()


async def test_a_second_taker_is_told_who_holds_it() -> None:
    kv = FakeKV()
    bus = make_bus(kv)
    first = await gpu_lock.try_acquire(bus, "transcriber")  # pyright: ignore[reportArgumentType]
    with pytest.raises(GpuBusyError) as raised:
        await gpu_lock.try_acquire(bus, "vision")  # pyright: ignore[reportArgumentType]
    assert raised.value.holder == "transcriber"
    await first.release()


async def test_release_deletes_the_entry_so_the_next_taker_succeeds() -> None:
    kv = FakeKV()
    bus = make_bus(kv)
    first = await gpu_lock.try_acquire(bus, "a")  # pyright: ignore[reportArgumentType]
    await first.release()
    assert kv.deleted == [subjects.GPU_LOCK_KEY]
    second = await gpu_lock.try_acquire(bus, "b")  # pyright: ignore[reportArgumentType]
    await second.release()


async def test_a_release_error_is_only_logged() -> None:
    kv = FakeKV()
    guard = await gpu_lock.try_acquire(make_bus(kv), "a")  # pyright: ignore[reportArgumentType]
    kv.delete_error = NatsError()
    await guard.release()


async def test_the_guard_is_an_async_context_manager() -> None:
    kv = FakeKV()
    async with await gpu_lock.try_acquire(make_bus(kv), "a"):  # pyright: ignore[reportArgumentType]
        assert subjects.GPU_LOCK_KEY in kv.entries
    assert subjects.GPU_LOCK_KEY not in kv.entries


async def test_the_lock_is_renewed_with_the_last_revision(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(gpu_lock, "RENEW_EVERY", 0.01)
    kv = FakeKV()
    guard = await gpu_lock.try_acquire(make_bus(kv), "a")  # pyright: ignore[reportArgumentType]
    await asyncio.sleep(0.08)
    await guard.release()
    assert len(kv.updates) >= 2
    key, value, first_revision = kv.updates[0]
    assert (key, value, first_revision) == (subjects.GPU_LOCK_KEY, b"a", 1)
    assert kv.updates[1][2] == 2
    assert not guard.lost


async def test_a_failed_renewal_marks_the_lock_lost(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(gpu_lock, "RENEW_EVERY", 0.01)
    kv = FakeKV()
    kv.update_error = NatsError()
    guard = await gpu_lock.try_acquire(make_bus(kv), "a")  # pyright: ignore[reportArgumentType]
    await asyncio.sleep(0.05)
    assert guard.lost
    await guard.release()


async def test_acquire_waits_until_the_holder_lets_go(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(gpu_lock, "POLL_EVERY", 0.01)
    kv = FakeKV()
    bus = make_bus(kv)
    holder = await gpu_lock.try_acquire(bus, "a")  # pyright: ignore[reportArgumentType]
    waiter = asyncio.create_task(gpu_lock.acquire(bus, "b", asyncio.Event()))  # pyright: ignore[reportArgumentType]
    await asyncio.sleep(0.05)
    assert not waiter.done()
    await holder.release()
    guard = await asyncio.wait_for(waiter, timeout=1)
    assert guard.holder == "b"
    await guard.release()


async def test_acquire_gives_up_when_stopped(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(gpu_lock, "POLL_EVERY", 0.01)
    kv = FakeKV()
    bus = make_bus(kv)
    holder = await gpu_lock.try_acquire(bus, "a")  # pyright: ignore[reportArgumentType]
    stop = asyncio.Event()
    stop.set()
    with pytest.raises(BusError, match="cancelled"):
        await gpu_lock.acquire(bus, "b", stop)  # pyright: ignore[reportArgumentType]
    await holder.release()


async def test_a_missing_bucket_is_a_bus_error() -> None:
    with pytest.raises(BusError, match="locks bucket"):
        await gpu_lock.try_acquire(make_bus(None), "a")  # pyright: ignore[reportArgumentType]


async def test_other_nats_errors_on_create_are_not_reported_as_busy() -> None:
    kv = FakeKV()
    kv.create_error = NatsError()
    with pytest.raises(BusError):
        await gpu_lock.try_acquire(make_bus(kv), "a")  # pyright: ignore[reportArgumentType]


async def test_the_holder_is_unknown_when_the_entry_vanished_between_calls() -> None:
    kv = FakeKV()

    async def create(key: str, value: bytes) -> int:
        raise KeyWrongLastSequenceError()

    kv.create = create  # pyright: ignore[reportAttributeAccessIssue]
    with pytest.raises(GpuBusyError) as raised:
        await gpu_lock.try_acquire(make_bus(kv), "a")  # pyright: ignore[reportArgumentType]
    assert raised.value.holder == "unknown"
