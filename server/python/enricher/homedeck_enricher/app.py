"""Wiring: telemetry → settings → Postgres → bus → health → heartbeat → work loops → wait
for the stop signal."""

import asyncio
from collections.abc import Awaitable, Callable

from homedeck_common import heartbeat, subjects
from homedeck_common.bus import Bus, ConsumerSpec, run_consumer
from homedeck_common.db import FailedJobs, PgHeartbeat, connect_pool, ping
from homedeck_common.health import ReadinessCheck, nats_check, serve
from homedeck_common.llm import LlmClient
from homedeck_common.logging import get_logger
from homedeck_common.machine import current as current_machine
from homedeck_common.privacy import PgLocalOnly
from homedeck_common.settings import ServerConfig, ServiceEnv
from homedeck_common.shutdown import install_signal_handlers, run_until_stopped
from homedeck_common.spending import PgSpending, Spending
from homedeck_enricher import __version__
from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.embedder import MODEL_TAG, Embedder
from homedeck_enricher.enrich_consumer import EnrichHandler
from homedeck_enricher.interests import ProfileManager
from homedeck_enricher.jobs import JOBS_ACK_WAIT, JobsHandler
from homedeck_enricher.msg_consumer import MsgHandler, MsgPipeline
from homedeck_enricher.relevance import RelevanceStage
from homedeck_enricher.rpc import EmbedResponder
from homedeck_enricher.service import EmbeddingService
from homedeck_enricher.sizing import choose

SERVICE = "enricher"
ENRICH_CONCURRENCY = 4

log = get_logger(__name__)


async def run() -> int:
    env = ServiceEnv.from_env(SERVICE)
    config = ServerConfig.load(env.paths.server_toml())
    stop = asyncio.Event()
    install_signal_handlers(stop)

    pool = await connect_pool(env.postgres(), stop, min_size=2)
    bus = await Bus.connect(env.nats, SERVICE, stop)
    machine = current_machine()
    sizing = choose(machine)
    embedder = Embedder(threads=sizing.threads)
    log.info(
        "configured",
        threads=sizing.threads,
        batch_items=sizing.batch_items,
        enrich_concurrency=ENRICH_CONCURRENCY,
        cpus=machine.cpus,
        memory_mb=machine.memory_mb,
        gpu_memory_mb=machine.gpu_memory_mb,
        local_model=machine.local_model,
    )
    cache = EmbeddingCache.from_url(env.valkey_url, MODEL_TAG)
    spending = Spending(config.spending, config.spending_zone(), PgSpending(pool))
    llm = LlmClient(env.litellm_url, env.litellm_key(), spending=spending)
    try:
        checks = [
            ReadinessCheck("postgres", lambda: ping(pool)),
            nats_check(bus),
            ReadinessCheck("model", _model_check(embedder)),
        ]
        service = EmbeddingService(embedder, cache)
        lookup = PgLocalOnly(pool)
        profile = ProfileManager(
            pool, env.paths.interests_toml(), service, float(config.relevance.threshold)
        )
        relevance = RelevanceStage(pool, bus, profile, llm, lookup, MODEL_TAG)
        pipeline = MsgPipeline(pool, bus, service, relevance, sizing.batch_items)
        failed = FailedJobs(pool)

        async def workers() -> None:
            await embedder.load()
            await profile.refresh()
            msg_spec = ConsumerSpec.new(
                subjects.STREAM_MSG.name,
                subjects.Consumers.ENRICHER_MSG,
                subjects.MSG_INGESTED_ALL,
                subjects.MSG_EDITED_ALL,
            ).with_concurrency(sizing.batch_items)
            enrich_spec = ConsumerSpec.new(
                subjects.STREAM_ENRICH.name,
                subjects.Consumers.ENRICHER_ENRICH,
                subjects.ENRICH_TRANSCRIPT,
                subjects.ENRICH_OCR,
                subjects.ENRICH_VISION,
                subjects.ENRICH_DOCUMENT,
                subjects.ENRICH_LINK,
            ).with_concurrency(ENRICH_CONCURRENCY)
            jobs_spec = ConsumerSpec.new(
                subjects.STREAM_JOBS.name, subjects.Consumers.ENRICHER_JOBS, subjects.JOB_TOPICS
            ).with_ack_wait(JOBS_ACK_WAIT)
            async with asyncio.TaskGroup() as group:
                group.create_task(pipeline.batcher.run(stop))
                group.create_task(profile.run(stop))
                group.create_task(EmbedResponder(bus, service).run(stop))
                group.create_task(
                    run_consumer(bus, msg_spec, MsgHandler(pipeline.batcher), failed, stop)
                )
                group.create_task(
                    run_consumer(bus, enrich_spec, EnrichHandler(pool, bus, service), failed, stop)
                )
                group.create_task(
                    run_consumer(
                        bus, jobs_spec, JobsHandler(pool, llm, lookup, MODEL_TAG), failed, stop
                    )
                )

        return await run_until_stopped(
            stop,
            {
                "health": serve(env.http_addr, checks, stop),
                "heartbeat": heartbeat.run(PgHeartbeat(pool, __version__), SERVICE, stop),
                "workers": workers(),
            },
        )
    finally:
        await llm.aclose()
        await cache.aclose()
        await bus.close()
        await pool.close()


def _model_check(embedder: Embedder) -> Callable[[], Awaitable[str | None]]:
    async def check() -> str | None:
        return None if embedder.loaded else "loading"

    return check
