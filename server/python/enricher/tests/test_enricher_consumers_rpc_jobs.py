# pyright: reportPrivateUsage=false
from datetime import UTC, datetime, timedelta
from types import SimpleNamespace
from typing import Any

import asyncpg
import numpy as np
import pytest
from enricher_fakes import DIM, FakeBus, FakeEmbedder, FakePool, fake_service, vector_for

from homedeck_common.bus import Delivery, HandlerRetry
from homedeck_common.events import (
    ENRICH_DONE_ADAPTER,
    EmbedReply,
    EmbedRequest,
    Envelope,
    LinkDone,
    LinkResult,
    MediaRef,
    MediaType,
    OcrDone,
    PeriodJob,
)
from homedeck_enricher import enrich_consumer, jobs, rpc
from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.enrich_consumer import EnrichHandler
from homedeck_enricher.jobs import JobsHandler
from homedeck_enricher.rpc import EmbedResponder
from homedeck_enricher.textrules import text_sha256

NOW = datetime(2026, 12, 20, 10, 0, tzinfo=UTC)
LONG = "Расшифровка голосового сообщения про открытие счёта в банке"


def delivery(subject: str, envelope: Envelope[Any]) -> Delivery:
    return Delivery(SimpleNamespace(subject=subject, data=envelope.encode()), 1)  # pyright: ignore[reportArgumentType]


@pytest.fixture
def recorded(monkeypatch: pytest.MonkeyPatch) -> dict[str, Any]:
    state: dict[str, Any] = {"known": {}, "upserts": [], "fail": False}

    async def existing(
        _pool: Any, keys: list[tuple[int, int]], _kind: str
    ) -> dict[tuple[int, int], tuple[str, str]]:
        return {key: state["known"][key] for key in keys if key in state["known"]}

    async def upsert(_pool: Any, rows: list[Any]) -> None:
        if state["fail"]:
            raise asyncpg.PostgresError("down")
        state["upserts"].extend(rows)

    monkeypatch.setattr(enrich_consumer.store, "existing", existing)
    monkeypatch.setattr(enrich_consumer.store, "upsert", upsert)
    return state


def handler(
    pool: FakePool, cache: EmbeddingCache, embedder: FakeEmbedder
) -> tuple[EnrichHandler, FakeBus]:
    bus = FakeBus()
    return EnrichHandler(pool, bus, fake_service(embedder, cache)), bus  # pyright: ignore[reportArgumentType]


def ocr(chat: int = 5, msg: int = 7) -> Envelope[Any]:
    media = MediaRef(
        chat_id=chat, msg_id=msg, date=NOW, sha256="ab" * 32, media_type=MediaType.PHOTO
    )
    return Envelope[OcrDone].new(
        "enrich.done.ocr", "vision", OcrDone(media=media, model="m", chars=10)
    )


def link(status: str = "ok", text: str | None = LONG) -> Envelope[Any]:
    result = LinkResult(
        url_hash="h1",
        url="https://example.com/a",
        domain="example.com",
        status=status,
        title="Заголовок",
        text=text,
        fetched_at=NOW,
    )
    return Envelope[LinkDone].new("enrich.done.link", "linker", LinkDone(link=result))


async def test_media_text_is_embedded_as_kind_media(
    recorded: dict[str, Any], cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    pool = FakePool({"FROM message_media": {"text": LONG, "description": None}})
    entry, bus = handler(pool, cache, embedder)
    await entry(delivery("enrich.done.ocr", ocr()))
    (row,) = recorded["upserts"]
    assert (row.kind, row.chat_id, row.msg_id, row.date) == ("media", 5, 7, NOW)
    assert bus.published[0][1].payload.target.value == "media"


async def test_text_and_description_are_embedded_together(
    recorded: dict[str, Any], cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    pool = FakePool(
        {"FROM message_media": {"text": LONG, "description": "На фото банковская карта"}}
    )
    entry, _ = handler(pool, cache, embedder)
    await entry(delivery("enrich.done.ocr", ocr()))
    assert embedder.calls == [[f"{LONG}\nНа фото банковская карта"]]


async def test_nothing_is_embedded_when_there_is_no_row_or_no_real_text(
    recorded: dict[str, Any], cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    for answer in (None, {"text": "ок", "description": None}):
        entry, bus = handler(FakePool({"FROM message_media": answer}), cache, embedder)
        await entry(delivery("enrich.done.ocr", ocr()))
        assert bus.published == []
    assert recorded["upserts"] == []
    assert embedder.calls == []


async def test_an_embedding_already_stored_for_the_same_text_is_kept(
    recorded: dict[str, Any], cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    recorded["known"][(5, 7)] = (text_sha256(LONG), "bge-m3")
    entry, bus = handler(
        FakePool({"FROM message_media": {"text": LONG, "description": None}}), cache, embedder
    )
    await entry(delivery("enrich.done.ocr", ocr()))
    assert recorded["upserts"] == []
    assert embedder.calls == []
    assert len(bus.published) == 1


async def test_a_link_text_is_embedded_once_for_every_message_that_carries_it(
    recorded: dict[str, Any], cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    rows = [{"chat_id": 5, "msg_id": 1, "date": NOW}, {"chat_id": 6, "msg_id": 2, "date": NOW}]
    entry, bus = handler(FakePool({"FROM message_links": rows}), cache, embedder)
    await entry(delivery("enrich.done.link", link()))
    assert len(embedder.calls) == 1
    assert sorted((row.chat_id, row.kind) for row in recorded["upserts"]) == [
        (5, "link"),
        (6, "link"),
    ]
    assert len(bus.published) == 2


@pytest.mark.parametrize("envelope", [link(status="blocked"), link(text=None)])
async def test_a_link_that_gave_no_text_is_skipped(
    envelope: Envelope[Any], recorded: dict[str, Any], cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    entry, bus = handler(
        FakePool({"FROM message_links": [{"chat_id": 1, "msg_id": 1, "date": NOW}]}),
        cache,
        embedder,
    )
    await entry(delivery("enrich.done.link", envelope))
    assert bus.published == []
    assert embedder.calls == []


async def test_a_database_failure_asks_for_a_retry(
    recorded: dict[str, Any], cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    recorded["fail"] = True
    entry, _ = handler(
        FakePool({"FROM message_media": {"text": LONG, "description": None}}), cache, embedder
    )
    with pytest.raises(HandlerRetry):
        await entry(delivery("enrich.done.ocr", ocr()))


def test_the_enrich_adapter_knows_the_variants_the_consumer_filters_on() -> None:
    assert ENRICH_DONE_ADAPTER is not None


class StubService:
    tag = "bge-m3"

    def __init__(self, loaded: bool = True, fail: bool = False) -> None:
        self.loaded = loaded
        self.fail = fail

    async def vectors(self, texts: list[str]) -> list[np.ndarray]:
        if self.fail:
            raise RuntimeError("boom")
        return [vector_for(text) for text in texts]


def responder(service: StubService) -> EmbedResponder:
    return EmbedResponder(FakeBus(), service)  # pyright: ignore[reportArgumentType]


async def test_a_query_gets_one_vector_per_text() -> None:
    reply = await responder(StubService())._answer(
        EmbedRequest(texts=["один", "два"]).to_json_bytes()
    )
    assert (reply.model, reply.dim, reply.error, len(reply.vectors)) == ("bge-m3", DIM, None, 2)
    assert len(reply.vectors[0]) == DIM


async def test_an_empty_request_gets_an_empty_reply() -> None:
    reply = await responder(StubService())._answer(EmbedRequest(texts=[]).to_json_bytes())
    assert reply.vectors == []
    assert reply.error is None


@pytest.mark.parametrize(
    ("request_bytes", "service", "fragment"),
    [
        (b"not json", StubService(), "does not parse"),
        (
            EmbedRequest(texts=["x"] * (rpc.MAX_TEXTS + 1)).to_json_bytes(),
            StubService(),
            "too many",
        ),
        (
            EmbedRequest(texts=["x" * (rpc.MAX_TEXT_CHARS + 1)]).to_json_bytes(),
            StubService(),
            "too long",
        ),
        (EmbedRequest(texts=["x"]).to_json_bytes(), StubService(loaded=False), "loading"),
        (EmbedRequest(texts=["x"]).to_json_bytes(), StubService(fail=True), "failed"),
    ],
)
async def test_bad_requests_and_failures_are_answered_with_an_error(
    request_bytes: bytes, service: StubService, fragment: str
) -> None:
    reply = await responder(service)._answer(request_bytes)
    assert reply.vectors == []
    assert reply.error is not None
    assert fragment in reply.error
    assert EmbedReply.model_validate_json(reply.to_json_bytes()).error == reply.error


async def test_the_limit_itself_is_allowed() -> None:
    reply = await responder(StubService())._answer(
        EmbedRequest(texts=["x"] * rpc.MAX_TEXTS).to_json_bytes()
    )
    assert reply.error is None
    assert len(reply.vectors) == rpc.MAX_TEXTS


@pytest.fixture
def topics_run(monkeypatch: pytest.MonkeyPatch) -> list[tuple[datetime, datetime]]:
    calls: list[tuple[datetime, datetime]] = []

    async def fake(
        _pool: Any,
        _llm: Any,
        _lookup: Any,
        _model: str,
        start: datetime,
        end: datetime,
        _progress: Any,
    ) -> int:
        calls.append((start, end))
        return 1

    monkeypatch.setattr(jobs, "run_topics", fake)
    return calls


def jobs_handler() -> JobsHandler:
    return JobsHandler(FakePool(), None, None, "bge-m3")  # pyright: ignore[reportArgumentType]


def job_delivery(subject: str, job: PeriodJob) -> Delivery:
    return delivery(subject, Envelope[PeriodJob].new(subject, "scheduler", job))


async def test_the_default_period_is_the_last_seven_days(
    topics_run: list[tuple[datetime, datetime]],
) -> None:
    await jobs_handler()(job_delivery("job.topics", PeriodJob(requested_by="cli")))
    ((start, end),) = topics_run
    assert (end - start).days == 7


async def test_an_explicit_period_is_used_and_a_reversed_one_is_ignored(
    topics_run: list[tuple[datetime, datetime]],
) -> None:
    start, end = NOW - timedelta(days=2), NOW
    await jobs_handler()(
        job_delivery("job.topics", PeriodJob.model_validate({"from": start, "to": end}))
    )
    assert topics_run == [(start, end)]
    await jobs_handler()(
        job_delivery("job.topics", PeriodJob.model_validate({"from": end, "to": start}))
    )
    assert len(topics_run) == 1


async def test_other_subjects_are_not_ours(topics_run: list[tuple[datetime, datetime]]) -> None:
    await jobs_handler()(job_delivery("job.hot", PeriodJob()))
    assert topics_run == []


async def test_a_database_error_in_the_job_is_retried(monkeypatch: pytest.MonkeyPatch) -> None:
    async def broken(*_args: Any) -> int:
        raise asyncpg.PostgresError("down")

    monkeypatch.setattr(jobs, "run_topics", broken)
    with pytest.raises(HandlerRetry):
        await jobs_handler()(job_delivery("job.topics", PeriodJob()))
