"""The `vision` consumer on the MEDIA stream: photos and documents."""

import asyncio
import contextlib

import asyncpg

from homedeck_common import subjects
from homedeck_common.bus import ConsumerSpec, Delivery, HandlerRetry
from homedeck_common.errors import BusError
from homedeck_common.events import MediaJob
from homedeck_vision.pipeline import MEDIA_FILTERS, Pipeline

KEEP_ALIVE = 60.0
#: Several keep-alive ticks: a missed one must not hand a running job to someone else.
ACK_WAIT = 5 * 60.0


def consumer_spec(concurrency: int) -> ConsumerSpec:
    return (
        ConsumerSpec.new(subjects.STREAM_MEDIA.name, subjects.Consumers.VISION, *MEDIA_FILTERS)
        .with_concurrency(concurrency)
        .with_ack_wait(ACK_WAIT)
    )


class VisionHandler:
    def __init__(self, pipeline: Pipeline) -> None:
        self._pipeline = pipeline

    async def __call__(self, delivery: Delivery) -> None:
        job = delivery.envelope(MediaJob).payload
        work: asyncio.Task[None] = asyncio.create_task(self._run(job, delivery.attempt))
        try:
            while True:
                done, _pending = await asyncio.wait({work}, timeout=KEEP_ALIVE)
                if done:
                    break
                await delivery.in_progress()
            await work
        except asyncio.CancelledError:
            work.cancel()
            with contextlib.suppress(asyncio.CancelledError):
                await work
            raise

    async def _run(self, job: MediaJob, attempt: int) -> None:
        try:
            await self._pipeline.run(job, attempt)
        except (asyncpg.PostgresError, OSError, BusError) as error:
            raise HandlerRetry(type(error).__name__) from error


