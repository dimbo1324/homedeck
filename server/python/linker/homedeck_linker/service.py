"""The LINK consumer's handler and the failed-job sink."""

from pydantic import ValidationError

from homedeck_common import subjects
from homedeck_common.bus import Bus, Delivery, HandlerRetry
from homedeck_common.events import (
    Envelope,
    FailedDone,
    LinkDone,
    LinkFound,
    blob_event_id,
    decode_envelope,
    enrich_subject,
)
from homedeck_common.logging import get_logger
from homedeck_linker.processor import Processor, Transient

log = get_logger(__name__)

MAX_ERROR_CHARS = 300


class LinkHandler:
    def __init__(self, bus: Bus, processor: Processor) -> None:
        self._bus = bus
        self._processor = processor

    async def __call__(self, delivery: Delivery) -> None:
        link = delivery.envelope(LinkFound).payload
        final_attempt = delivery.attempt >= subjects.MAX_DELIVER
        try:
            result = await self._processor.process(link, final_attempt)
        except Transient as error:
            raise HandlerRetry(str(error)) from error
        done = LinkDone(link=result)
        envelope = Envelope[LinkDone].with_id(
            blob_event_id("link", result.url_hash), enrich_subject(done), self._bus.source, done
        )
        await self._publish(enrich_subject(done), envelope)

    async def _publish(self, subject: str, envelope: Envelope[LinkDone]) -> None:
        try:
            await self._bus.publish(subject, envelope)
        except Exception as error:
            raise HandlerRetry(f"could not publish the result: {type(error).__name__}") from error


class FailedSink:
    """There is no `failed_jobs` table here: a job set aside for good becomes an
    `enrich.done.failed` event, and the consumer loop raises the `job_failed` alert."""

    def __init__(self, bus: Bus) -> None:
        self._bus = bus

    async def record(
        self, stream: str, subject: str, payload: bytes, error: str, attempts: int
    ) -> None:
        url_hash = _url_hash_of(payload)
        done = FailedDone(
            stage="link",
            url_hash=url_hash,
            error=f"{error[:MAX_ERROR_CHARS]} (after {attempts} attempts)",
        )
        event_subject = enrich_subject(done)
        key = url_hash or f"{stream}:{subject}:{attempts}"
        envelope = Envelope[FailedDone].with_id(
            blob_event_id("link-failed", key), event_subject, self._bus.source, done
        )
        await self._bus.publish(event_subject, envelope)


def _url_hash_of(payload: bytes) -> str | None:
    try:
        return decode_envelope(payload, LinkFound).payload.url_hash
    except (ValidationError, ValueError):
        return None
