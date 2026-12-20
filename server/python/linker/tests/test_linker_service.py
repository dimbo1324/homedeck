import asyncio
from types import SimpleNamespace
from typing import Any

import pytest

from homedeck_common import subjects
from homedeck_common.bus import Delivery, HandlerFatal, HandlerRetry
from homedeck_common.errors import BusError
from homedeck_common.events import Envelope, LinkDone, LinkFound, LinkResult, utc_now
from homedeck_linker.processor import Transient
from homedeck_linker.service import FailedSink, LinkHandler


class FakeBus:
    source = "linker"

    def __init__(self, fail: bool = False) -> None:
        self.fail = fail
        self.published: list[tuple[str, Envelope[Any]]] = []

    async def publish(self, subject: str, envelope: Envelope[Any]) -> None:
        if self.fail:
            raise BusError("publish failed")
        self.published.append((subject, envelope))


class FakeProcessor:
    def __init__(self, outcome: Any) -> None:
        self.outcome = outcome
        self.calls: list[tuple[LinkFound, bool]] = []

    async def process(self, link: LinkFound, final_attempt: bool) -> LinkResult:
        self.calls.append((link, final_attempt))
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


def found() -> LinkFound:
    return LinkFound(
        url="https://example.org/a", url_hash="abc123", chat_id=-5, msg_id=9, date=utc_now()
    )


def delivery(payload: bytes | None = None, attempt: int = 1) -> Delivery:
    body = (
        payload
        if payload is not None
        else Envelope[LinkFound].new("link.found", "indexer", found()).encode()
    )
    return Delivery(SimpleNamespace(subject="link.found", data=body), attempt)  # pyright: ignore[reportArgumentType]


def result(status: str = "ok") -> LinkResult:
    return LinkResult(
        url_hash="abc123",
        url="https://example.org/a",
        domain="example.org",
        status=status,
        fetched_at=utc_now(),
        text="body",
    )


def handler(outcome: Any, bus: FakeBus | None = None) -> tuple[LinkHandler, FakeBus, FakeProcessor]:
    bus = bus or FakeBus()
    processor = FakeProcessor(outcome)
    return LinkHandler(bus, processor), bus, processor  # pyright: ignore[reportArgumentType]


async def test_a_result_is_published_on_the_link_subject_with_a_stable_id() -> None:
    instance, bus, _ = handler(result())
    await instance(delivery())
    subject, envelope = bus.published[0]
    assert subject == subjects.ENRICH_LINK == envelope.kind
    assert envelope.id == "link:abc123"
    assert envelope.source == "linker"
    payload = envelope.payload
    assert isinstance(payload, LinkDone)
    assert payload.link.status == "ok"
    assert payload.internal is None
    assert envelope.encode().decode().count('"kind":"link"') == 1


async def test_the_same_link_twice_gets_the_same_event_id_so_the_server_drops_the_repeat() -> None:
    instance, bus, _ = handler(result())
    await instance(delivery())
    await instance(delivery(attempt=2))
    assert bus.published[0][1].id == bus.published[1][1].id


@pytest.mark.parametrize(
    ("attempt", "final"),
    [(1, False), (4, False), (subjects.MAX_DELIVER, True), (subjects.MAX_DELIVER + 1, True)],
)
async def test_only_the_last_delivery_is_told_to_give_a_result_instead_of_retrying(
    attempt: int, final: bool
) -> None:
    instance, _, processor = handler(result())
    await instance(delivery(attempt=attempt))
    assert processor.calls[0][1] is final
    assert processor.calls[0][0].url_hash == "abc123"


async def test_a_transient_outcome_is_a_retry_and_publishes_nothing() -> None:
    instance, bus, _ = handler(Transient("the request timed out"))
    with pytest.raises(HandlerRetry):
        await instance(delivery())
    assert bus.published == []


async def test_a_publish_that_fails_is_a_retry_so_the_message_is_not_acknowledged() -> None:
    instance, _, _ = handler(result(), FakeBus(fail=True))
    with pytest.raises(HandlerRetry):
        await instance(delivery())


@pytest.mark.parametrize(
    "payload",
    [
        b"not json",
        b"{}",
        b'{"v":1,"id":"x","type":"t","ts":"2026-01-01T00:00:00Z","source":"s","payload":{"url":1}}',
    ],
)
async def test_a_payload_that_does_not_parse_is_fatal_and_its_error_does_not_quote_it(
    payload: bytes,
) -> None:
    instance, bus, processor = handler(result())
    with pytest.raises(HandlerFatal) as caught:
        await instance(delivery(payload))
    assert "not json" not in str(caught.value)
    assert processor.calls == []
    assert bus.published == []


async def test_a_job_set_aside_becomes_a_failed_event_with_the_url_hash_only() -> None:
    bus = FakeBus()
    sink = FailedSink(bus)  # pyright: ignore[reportArgumentType]
    await sink.record("LINK", "link.found", delivery().payload, "unexpected RuntimeError", 5)
    subject, envelope = bus.published[0]
    assert subject == subjects.ENRICH_FAILED == envelope.kind
    body = envelope.payload.model_dump()
    assert (body["kind"], body["stage"], body["url_hash"]) == ("failed", "link", "abc123")
    assert body["error"] == "unexpected RuntimeError (after 5 attempts)"
    assert "example.org" not in envelope.encode().decode()
    assert envelope.id == "link-failed:abc123"


async def test_an_unreadable_payload_still_produces_a_failed_event_without_a_hash() -> None:
    bus = FakeBus()
    sink = FailedSink(bus)  # pyright: ignore[reportArgumentType]
    await sink.record("LINK", "link.found", b"\xff\xfe garbage", "payload does not parse", 1)
    _, envelope = bus.published[0]
    assert envelope.payload.model_dump()["url_hash"] is None
    assert envelope.id.startswith("link-failed:LINK:link.found")


async def test_a_long_error_is_cut() -> None:
    bus = FakeBus()
    await FailedSink(bus).record("LINK", "link.found", delivery().payload, "x" * 5000, 5)  # pyright: ignore[reportArgumentType]
    assert len(bus.published[0][1].payload.model_dump()["error"]) < 400


async def test_a_failed_publish_in_the_sink_reaches_the_consumer_loop_which_logs_it() -> None:
    sink = FailedSink(FakeBus(fail=True))  # pyright: ignore[reportArgumentType]
    with pytest.raises(BusError):
        await sink.record("LINK", "link.found", delivery().payload, "boom", 5)
    await asyncio.sleep(0)
