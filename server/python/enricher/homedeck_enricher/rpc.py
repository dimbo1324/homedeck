"""`rpc.embed` on core NATS: the agent embeds its questions here (`EmbedRequest` →
`EmbedReply`). Shares the model, its lock and the cache with the batch work."""

import asyncio
from typing import Final

from nats.aio.msg import Msg
from nats.errors import Error as NatsError
from pydantic import ValidationError

from homedeck_common import subjects
from homedeck_common.bus import Bus
from homedeck_common.events import EmbedReply, EmbedRequest
from homedeck_common.logging import get_logger
from homedeck_enricher.service import EmbeddingService
from homedeck_enricher.vectors import DIM

log = get_logger(__name__)

MAX_TEXTS: Final = 256
MAX_TEXT_CHARS: Final = 8000


class EmbedResponder:
    def __init__(self, bus: Bus, service: EmbeddingService) -> None:
        self._bus = bus
        self._service = service

    async def run(self, stop: asyncio.Event) -> None:
        subscription = await self._bus.client.subscribe(  # pyright: ignore[reportUnknownMemberType]
            subjects.RPC_EMBED, queue="enricher", cb=self._on_request
        )
        log.info("rpc.embed is answered")
        try:
            await stop.wait()
        finally:
            await subscription.drain()

    async def _on_request(self, msg: Msg) -> None:
        if not msg.reply:
            return
        reply = await self._answer(msg.data)
        try:
            await msg.respond(reply.to_json_bytes())
        except (NatsError, OSError) as error:
            log.warning("could not answer rpc.embed", error_type=type(error).__name__)

    async def _answer(self, data: bytes) -> EmbedReply:
        tag = self._service.tag
        try:
            request = EmbedRequest.model_validate_json(data)
        except ValidationError:
            return _failure(tag, "the request does not parse")
        if len(request.texts) > MAX_TEXTS or any(len(t) > MAX_TEXT_CHARS for t in request.texts):
            return _failure(tag, "too many texts or a text that is too long")
        if not self._service.loaded:
            return _failure(tag, "the embedding model is still loading")
        try:
            vectors = await self._service.vectors(request.texts)
        except RuntimeError as error:
            log.warning("rpc.embed failed", error_type=type(error).__name__)
            return _failure(tag, "embedding failed")
        return EmbedReply(
            model=tag, dim=DIM, vectors=[vector.tolist() for vector in vectors], error=None
        )


def _failure(model: str, reason: str) -> EmbedReply:
    return EmbedReply(model=model, dim=DIM, vectors=[], error=reason)
