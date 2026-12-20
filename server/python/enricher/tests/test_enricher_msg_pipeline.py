from datetime import UTC, datetime
from types import SimpleNamespace
from typing import Any, cast

import numpy as np
import pytest
from enricher_fakes import FakeBus, FakeEmbedder, FakePool, fake_service, vector_for

from homedeck_common.bus import Delivery, HandlerFatal, HandlerRetry
from homedeck_common.errors import BusError
from homedeck_common.events import Envelope, MsgEdited, MsgIngested
from homedeck_enricher import msg_consumer, store
from homedeck_enricher.batcher import MicroBatcher
from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.msg_consumer import MsgHandler, MsgItem, MsgPipeline
from homedeck_enricher.textrules import text_sha256

DATE = datetime(2026, 12, 20, 10, 0, tzinfo=UTC)
TEXT = "Сегодня открыли счёт в банке без вида на жительство"


class FakeRelevance:
    def __init__(self) -> None:
        self.seen: list[Any] = []

    async def run(self, items: list[Any]) -> None:
        self.seen.extend(items)


class Store:
    def __init__(self) -> None:
        self.known: dict[tuple[int, int], tuple[str, str]] = {}
        self.same_text: np.ndarray | None = None
        self.same_text_asked: list[int] = []
        self.upserts: list[store.EmbeddingRow] = []
        self.deleted: list[tuple[int, int]] = []


@pytest.fixture
def fake_store(monkeypatch: pytest.MonkeyPatch) -> Store:
    state = Store()

    async def existing(
        _pool: Any, keys: list[tuple[int, int]], _kind: str
    ) -> dict[tuple[int, int], tuple[str, str]]:
        return {key: state.known[key] for key in keys if key in state.known}

    async def vector_of_same_text(_pool: Any, text_hash: int, _model: str) -> np.ndarray | None:
        state.same_text_asked.append(text_hash)
        return state.same_text

    async def upsert(_pool: Any, rows: list[store.EmbeddingRow]) -> None:
        state.upserts.extend(rows)

    async def delete_text(_pool: Any, chat_id: int, msg_id: int) -> None:
        state.deleted.append((chat_id, msg_id))

    monkeypatch.setattr(msg_consumer.store, "existing", existing)
    monkeypatch.setattr(msg_consumer.store, "vector_of_same_text", vector_of_same_text)
    monkeypatch.setattr(msg_consumer.store, "upsert", upsert)
    monkeypatch.setattr(msg_consumer.store, "delete_text", delete_text)
    return state


def pipeline(
    embedder: FakeEmbedder, cache: EmbeddingCache, bus: FakeBus | None = None
) -> tuple[MsgPipeline, FakeRelevance, FakeBus]:
    relevance, bus = FakeRelevance(), bus or FakeBus()
    return MsgPipeline(FakePool(), bus, fake_service(embedder, cache), relevance), relevance, bus  # pyright: ignore[reportArgumentType]


def item(
    msg_id: int = 1, text: str | None = TEXT, text_hash: int | None = None, version: int = 0
) -> MsgItem:
    return MsgItem(5, msg_id, DATE, text, text_hash, version)


async def test_a_new_message_is_embedded_stored_scored_and_announced(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    pipe, relevance, bus = pipeline(embedder, cache)
    assert await pipe.process([item()]) == [None]
    assert embedder.calls == [[TEXT]]
    (row,) = fake_store.upserts
    assert (row.chat_id, row.msg_id, row.kind, row.model, row.sha256) == (
        5,
        1,
        "text",
        "bge-m3",
        text_sha256(TEXT),
    )
    assert [r.msg_id for r in relevance.seen] == [1]
    ((subject, envelope),) = bus.published
    assert subject == "enrich.done.embedding"
    assert envelope.id == "embedding:5:1:0"
    assert envelope.payload.target.value == "text"


async def test_the_cache_comes_first(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    await cache.put_many({text_sha256(TEXT): vector_for(TEXT)})
    pipe, _, _ = pipeline(embedder, cache)
    await pipe.process([item(text_hash=77)])
    assert embedder.calls == []
    assert fake_store.same_text_asked == []
    assert len(fake_store.upserts) == 1


async def test_an_exact_duplicate_copies_the_vector_instead_of_computing(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    fake_store.same_text = vector_for("копия")
    pipe, _, _ = pipeline(embedder, cache)
    await pipe.process([item(text_hash=77)])
    assert fake_store.same_text_asked == [77]
    assert embedder.calls == []
    assert np.allclose(fake_store.upserts[0].vector, vector_for("копия"))


async def test_the_model_is_the_last_resort(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    pipe, _, _ = pipeline(embedder, cache)
    await pipe.process([item(text_hash=77)])
    assert fake_store.same_text_asked == [77]
    assert embedder.calls == [[TEXT]]


async def test_identical_texts_in_one_batch_cost_one_embedding(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    pipe, _, _ = pipeline(embedder, cache)
    await pipe.process([item(1), item(2)])
    assert embedder.calls == [[TEXT]]
    assert [row.msg_id for row in fake_store.upserts] == [1, 2]


async def test_a_redelivery_writes_nothing_but_still_announces(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    fake_store.known[(5, 1)] = (text_sha256(TEXT), "bge-m3")
    pipe, relevance, bus = pipeline(embedder, cache)
    assert await pipe.process([item()]) == [None]
    assert embedder.calls == []
    assert fake_store.upserts == []
    assert relevance.seen == []
    assert len(bus.published) == 1


async def test_a_message_that_is_not_worth_an_embedding_is_skipped(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    pipe, _, bus = pipeline(embedder, cache)
    assert await pipe.process([item(text="ок"), item(2, text=None)]) == [None, None]
    assert embedder.calls == []
    assert bus.published == []
    assert fake_store.deleted == []


async def test_an_edit_that_leaves_nothing_to_embed_removes_the_stale_embedding(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    pipe, _, _ = pipeline(embedder, cache)
    await pipe.process([item(text="ок", version=1_800_000_000)])
    assert fake_store.deleted == [(5, 1)]


async def test_an_edit_with_new_text_is_embedded_and_announced_under_its_own_id(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    fake_store.known[(5, 1)] = ("old-sha", "bge-m3")
    pipe, _, bus = pipeline(embedder, cache)
    await pipe.process([item(version=1_800_000_123)])
    assert len(fake_store.upserts) == 1
    assert bus.published[0][1].id == "embedding:5:1:1800000123"


async def test_a_model_failure_asks_for_a_retry_of_every_embedded_message(
    fake_store: Store, cache: EmbeddingCache
) -> None:
    pipe, _, _ = pipeline(FakeEmbedder(fail=True), cache)
    results = await pipe.process([item(1), item(2, text="ок")])
    assert isinstance(results[0], HandlerRetry)
    assert results[1] is None
    assert fake_store.upserts == []


async def test_a_publish_failure_retries_only_that_message(
    fake_store: Store, cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    pipe, _, _ = pipeline(embedder, cache, FakeBus(fail=BusError("down")))
    results = await pipe.process([item()])
    assert isinstance(results[0], HandlerRetry)
    assert len(fake_store.upserts) == 1


class FakeBatcher:
    def __init__(self) -> None:
        self.items: list[MsgItem] = []

    async def submit(self, entry: MsgItem) -> None:
        self.items.append(entry)


def delivery(subject: str, payload: bytes) -> Delivery:
    return Delivery(SimpleNamespace(subject=subject, data=payload), 1)  # pyright: ignore[reportArgumentType]


async def test_an_ingested_event_becomes_a_batch_item() -> None:
    batcher = FakeBatcher()
    event = MsgIngested(chat_id=5, msg_id=9, date=DATE, text=TEXT, text_hash=42)
    await MsgHandler(cast("MicroBatcher[MsgItem]", batcher))(
        delivery(
            "msg.ingested.5", Envelope[MsgIngested].new("msg.ingested.5", "indexer", event).encode()
        )
    )
    assert batcher.items == [MsgItem(5, 9, DATE, TEXT, 42, 0)]


async def test_an_edited_event_is_versioned_by_its_edit_time() -> None:
    batcher = FakeBatcher()
    edit_date = datetime(2026, 12, 21, 8, 0, tzinfo=UTC)
    event = MsgEdited(
        chat_id=5, msg_id=9, date=DATE, edit_date=edit_date, text="новый текст сообщения"
    )
    await MsgHandler(cast("MicroBatcher[MsgItem]", batcher))(
        delivery("msg.edited.5", Envelope[MsgEdited].new("msg.edited.5", "indexer", event).encode())
    )
    assert batcher.items[0].version == int(edit_date.timestamp())


async def test_other_subjects_are_ignored_and_a_broken_payload_is_fatal() -> None:
    batcher = FakeBatcher()
    handler = MsgHandler(cast("MicroBatcher[MsgItem]", batcher))
    await handler(delivery("msg.deleted.5", b"{}"))
    assert batcher.items == []
    with pytest.raises(HandlerFatal):
        await handler(delivery("msg.ingested.5", b'{"v": 1}'))
