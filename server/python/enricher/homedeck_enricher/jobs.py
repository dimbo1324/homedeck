"""`job.topics` on the JOBS stream."""

from datetime import timedelta
from typing import Any

import asyncpg

from homedeck_common import subjects
from homedeck_common.bus import Delivery, HandlerRetry
from homedeck_common.events import PeriodJob, utc_now
from homedeck_common.llm import LlmClient
from homedeck_common.logging import get_logger, process
from homedeck_common.privacy import LocalOnlyLookup
from homedeck_enricher.topics import run_topics

log = get_logger(__name__)

DEFAULT_DAYS = 7
JOBS_ACK_WAIT = 30 * 60.0


class JobsHandler:
    def __init__(
        self,
        pool: "asyncpg.Pool[Any]",
        llm: LlmClient,
        lookup: LocalOnlyLookup,
        model: str,
    ) -> None:
        self._pool = pool
        self._llm = llm
        self._lookup = lookup
        self._model = model

    async def __call__(self, delivery: Delivery) -> None:
        if delivery.subject != subjects.JOB_TOPICS:
            return
        job = delivery.envelope(PeriodJob).payload
        end = job.to or utc_now()
        start = job.from_ or end - timedelta(days=DEFAULT_DAYS)
        if start >= end:
            return
        try:
            async with process("enricher.topics", requested_by=job.requested_by):
                await run_topics(
                    self._pool,
                    self._llm,
                    self._lookup,
                    self._model,
                    start,
                    end,
                    delivery.in_progress,
                )
        except (asyncpg.PostgresError, OSError, MemoryError) as error:
            raise HandlerRetry(f"topics failed: {type(error).__name__}") from error
