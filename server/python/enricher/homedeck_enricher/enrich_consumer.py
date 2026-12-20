"""Embeddings of what the other services extracted: transcripts, OCR text, picture
descriptions, document text (kind `media`) and the text behind a link (kind `link`, for every
message that carries the link)."""

from datetime import datetime
from typing import Any

import asyncpg

from homedeck_common import subjects
from homedeck_common.bus import Bus, Delivery, HandlerRetry
from homedeck_common.errors import BusError
from homedeck_common.events import (
    ENRICH_DONE_ADAPTER,
    DocumentDone,
    EmbeddingDone,
    EmbeddingTarget,
    Envelope,
    LinkDone,
    LinkResult,
    MediaRef,
    OcrDone,
    TranscriptDone,
    VisionDone,
    message_event_id,
)
from homedeck_common.logging import get_logger
from homedeck_enricher import store
from homedeck_enricher.service import EmbeddingService
from homedeck_enricher.textrules import clip, text_sha256, worth_embedding

log = get_logger(__name__)

LINK_FANOUT = 500


class EnrichHandler:
    def __init__(self, pool: "asyncpg.Pool[Any]", bus: Bus, service: EmbeddingService) -> None:
        self._pool = pool
        self._bus = bus
        self._service = service

    async def __call__(self, delivery: Delivery) -> None:
        done = delivery.envelope(ENRICH_DONE_ADAPTER).payload
        try:
            if isinstance(done, TranscriptDone | OcrDone | VisionDone | DocumentDone):
                await self._media(done.media)
            elif isinstance(done, LinkDone):
                await self._link(done.link)
        except (asyncpg.PostgresError, OSError, RuntimeError, BusError) as error:
            raise HandlerRetry(f"embedding failed: {type(error).__name__}") from error

    async def _media(self, media: MediaRef) -> None:
        row = await self._pool.fetchrow(
            "SELECT text, description FROM message_media WHERE chat_id = $1 AND msg_id = $2",
            media.chat_id,
            media.msg_id,
        )
        if row is None:
            return
        text = clip("\n".join(part for part in (row["text"], row["description"]) if part))
        if not worth_embedding(text):
            return
        await self._embed_for(text, "media", [(media.chat_id, media.msg_id, media.date)])

    async def _link(self, link: LinkResult) -> None:
        if link.status != "ok" or not link.text:
            return
        text = clip("\n".join(part for part in (link.title, link.text) if part))
        if not worth_embedding(text):
            return
        rows = await self._pool.fetch(
            "SELECT chat_id, msg_id, date FROM message_links WHERE url_hash = $1 "
            "ORDER BY date DESC LIMIT $2",
            link.url_hash,
            LINK_FANOUT,
        )
        if not rows:
            return
        await self._embed_for(text, "link", [(r["chat_id"], r["msg_id"], r["date"]) for r in rows])

    async def _embed_for(
        self, text: str, kind: str, targets: list[tuple[int, int, datetime]]
    ) -> None:
        sha = text_sha256(text)
        tag = self._service.tag
        known = await store.existing(self._pool, [(c, m) for c, m, _ in targets], kind)
        pending = [t for t in targets if known.get((t[0], t[1])) != (sha, tag)]
        if pending:
            (vector,) = await self._service.vectors([text])
            await store.upsert(
                self._pool,
                [store.EmbeddingRow(c, m, kind, d, tag, sha, vector) for c, m, d in pending],
            )
        target = EmbeddingTarget.MEDIA if kind == "media" else EmbeddingTarget.LINK
        version = int(sha[:12], 16)
        for chat_id, msg_id, _ in targets:
            done = EmbeddingDone(chat_id=chat_id, msg_id=msg_id, target=target, model=tag)
            envelope = Envelope[EmbeddingDone].with_id(
                message_event_id(f"embedding.{kind}", chat_id, msg_id, version),
                subjects.ENRICH_EMBEDDING,
                self._bus.source,
                done,
            )
            await self._bus.publish(subjects.ENRICH_EMBEDDING, envelope)
