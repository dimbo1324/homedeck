"""Level 1 on the MSG stream: `msg.ingested.>` and `msg.edited.>`.

Handlers submit their message to a micro-batcher; a batch is embedded, written, scored for
relevance and announced, and only then do the handlers return and the messages get their
acknowledgement."""

import asyncio
from dataclasses import dataclass
from datetime import datetime
from typing import Any

import asyncpg

from homedeck_common import subjects
from homedeck_common.bus import Bus, Delivery, HandlerRetry
from homedeck_common.errors import BusError
from homedeck_common.events import (
    EmbeddingDone,
    EmbeddingTarget,
    Envelope,
    MsgEdited,
    MsgIngested,
    message_event_id,
)
from homedeck_common.logging import get_logger, note, process, skipped
from homedeck_enricher import store
from homedeck_enricher.batcher import MicroBatcher
from homedeck_enricher.relevance import RelevanceItem, RelevanceStage
from homedeck_enricher.service import EmbeddingService
from homedeck_enricher.textrules import clip, text_sha256, worth_embedding
from homedeck_enricher.vectors import Vector

log = get_logger(__name__)

BATCH_ITEMS = 32
BATCH_WAIT = 2.0


@dataclass(frozen=True, slots=True)
class MsgItem:
    chat_id: int
    msg_id: int
    date: datetime
    text: str | None
    text_hash: int | None
    version: int


@dataclass(slots=True)
class _Work:
    item: MsgItem
    text: str
    sha: str
    vector: Vector | None = None
    written: bool = False


class MsgPipeline:
    def __init__(
        self,
        pool: "asyncpg.Pool[Any]",
        bus: Bus,
        service: EmbeddingService,
        relevance: RelevanceStage,
        batch_items: int = BATCH_ITEMS,
    ) -> None:
        self._pool = pool
        self._bus = bus
        self._service = service
        self._relevance = relevance
        self.batcher: MicroBatcher[MsgItem] = MicroBatcher(self.process, batch_items, BATCH_WAIT)

    async def process(self, items: list[MsgItem]) -> list[Exception | None]:
        async with process("enricher.embed", level="debug", items=len(items)):
            return await self._process_batch(items)

    async def _process_batch(self, items: list[MsgItem]) -> list[Exception | None]:
        results: list[Exception | None] = [None] * len(items)
        work: list[tuple[int, _Work]] = []
        for index, item in enumerate(items):
            if item.text is not None and worth_embedding(item.text):
                text = clip(item.text)
                work.append((index, _Work(item, text, text_sha256(text))))
            elif item.version != 0:
                try:
                    await store.delete_text(self._pool, item.chat_id, item.msg_id)
                except (asyncpg.PostgresError, OSError) as error:
                    results[index] = HandlerRetry(type(error).__name__)
        if not work:
            skipped()
            return results
        note("texts", len(work))
        try:
            fresh = await self._embed_and_write([w for _, w in work])
        except (asyncpg.PostgresError, OSError, RuntimeError) as error:
            failure = HandlerRetry(f"embedding failed: {type(error).__name__}")
            for index, _ in work:
                results[index] = results[index] or failure
            return results

        await self._relevance.run(
            [
                RelevanceItem(w.item.chat_id, w.item.msg_id, w.item.date, w.text, w.vector)
                for w in fresh
                if w.vector is not None
            ]
        )
        announced = await asyncio.gather(
            *(self._announce(w.item) for _, w in work), return_exceptions=True
        )
        for (index, _), outcome in zip(work, announced, strict=True):
            if isinstance(outcome, Exception):
                results[index] = HandlerRetry(f"announce failed: {type(outcome).__name__}")
        return results

    async def _embed_and_write(self, work: list[_Work]) -> list[_Work]:
        """Returns the items that got a new embedding (the ones relevance should look at)."""
        known = await store.existing(
            self._pool, [(w.item.chat_id, w.item.msg_id) for w in work], "text"
        )
        todo = [
            w
            for w in work
            if known.get((w.item.chat_id, w.item.msg_id)) != (w.sha, self._service.tag)
        ]
        if not todo:
            return []
        by_hash = await self._service.cached(list({w.sha for w in todo}))
        copied: dict[str, Vector] = {}
        for w in todo:
            if w.sha in by_hash or w.sha in copied or w.item.text_hash is None:
                continue
            same = await store.vector_of_same_text(self._pool, w.item.text_hash, self._service.tag)
            if same is not None:
                copied[w.sha] = same
        by_hash.update(copied)
        missing = {w.sha: w.text for w in todo if w.sha not in by_hash}
        by_hash.update(await self._service.compute(missing))
        note("computed", len(missing))
        note("reused", len(todo) - len(missing))

        rows: list[store.EmbeddingRow] = []
        for w in todo:
            w.vector = by_hash[w.sha]
            rows.append(
                store.EmbeddingRow(
                    w.item.chat_id,
                    w.item.msg_id,
                    "text",
                    w.item.date,
                    self._service.tag,
                    w.sha,
                    w.vector,
                )
            )
        await store.upsert(self._pool, rows)
        for w in todo:
            w.written = True
        return todo

    async def _announce(self, item: MsgItem) -> None:
        done = EmbeddingDone(
            chat_id=item.chat_id,
            msg_id=item.msg_id,
            target=EmbeddingTarget.TEXT,
            model=self._service.tag,
        )
        envelope = Envelope[EmbeddingDone].with_id(
            message_event_id("embedding", item.chat_id, item.msg_id, item.version),
            subjects.ENRICH_EMBEDDING,
            self._bus.source,
            done,
        )
        try:
            await self._bus.publish(subjects.ENRICH_EMBEDDING, envelope)
        except BusError as error:
            raise HandlerRetry("could not publish the embedding event") from error


class MsgHandler:
    def __init__(self, batcher: MicroBatcher[MsgItem]) -> None:
        self._batcher = batcher

    async def __call__(self, delivery: Delivery) -> None:
        subject = delivery.subject
        if subject.startswith("msg.ingested."):
            ingested = delivery.envelope(MsgIngested).payload
            item = MsgItem(
                ingested.chat_id,
                ingested.msg_id,
                ingested.date,
                ingested.text,
                ingested.text_hash,
                0,
            )
        elif subject.startswith("msg.edited."):
            edited = delivery.envelope(MsgEdited).payload
            item = MsgItem(
                edited.chat_id,
                edited.msg_id,
                edited.date,
                edited.text,
                edited.text_hash,
                int(edited.edit_date.timestamp()),
            )
        else:
            return
        await self._batcher.submit(item)
