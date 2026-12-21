"""Service skeleton (conventions): logging, environment, Postgres, bus, health, heartbeat,
the work loop, wait for the shutdown signal, finish within the grace period."""

import asyncio
import contextlib
import os
import shutil
from functools import partial

import pytesseract

from homedeck_common import db, health, heartbeat
from homedeck_common.bus import Bus, run_consumer
from homedeck_common.errors import CommonError
from homedeck_common.llm import LlmClient
from homedeck_common.logging import get_logger
from homedeck_common.privacy import PgLocalOnly
from homedeck_common.settings import ServerConfig, ServiceEnv
from homedeck_common.shutdown import install_signal_handlers, run_until_stopped
from homedeck_common.spending import PgSpending, Spending
from homedeck_common.storage import Storage
from homedeck_vision import __version__, waiting
from homedeck_vision.config import VisionConfig
from homedeck_vision.describe import Describer
from homedeck_vision.handler import VisionHandler, consumer_spec
from homedeck_vision.pipeline import Pipeline

SERVICE = "vision"

log = get_logger(__name__)


def _tesseract_check(config: VisionConfig) -> health.ReadinessCheck:
    command = config.tesseract_cmd or pytesseract.pytesseract.tesseract_cmd

    async def check() -> str | None:
        return None if shutil.which(command) else "tesseract is not installed"

    return health.ReadinessCheck("tesseract", check)


async def run() -> int:
    # One Tesseract thread per job: parallelism comes from the jobs, not from OpenMP.
    os.environ.setdefault("OMP_THREAD_LIMIT", "1")
    env = ServiceEnv.from_env(SERVICE)
    config = VisionConfig.from_env()
    stop = asyncio.Event()
    install_signal_handlers(stop)

    pool = await db.connect_pool(env.postgres(), stop)
    bus = await Bus.connect(env.nats, SERVICE, stop)
    server_config = ServerConfig.load(env.paths.server_toml())
    spending = Spending(server_config.spending, server_config.spending_zone(), PgSpending(pool))
    llm = LlmClient(env.litellm_url, env.litellm_key(), spending=spending)

    def storage() -> Storage:
        return Storage.load(env.paths)

    pipeline = Pipeline(
        pool=pool,
        bus=bus,
        describer=Describer(llm, PgLocalOnly(pool)),
        config=config,
        storage=storage,
        stop=stop,
    )
    checks = [
        health.nats_check(bus),
        health.ReadinessCheck("postgres", partial(db.ping, pool)),
        _tesseract_check(config),
    ]
    try:
        log.info(
            "configured",
            ocr_languages=config.ocr_languages,
            concurrency=config.concurrency,
            enabled=config.enabled,
            short_ocr_chars=config.short_ocr_chars,
        )
        return await run_until_stopped(
            stop,
            {
                "health": health.serve(env.http_addr, checks, stop),
                "heartbeat": heartbeat.run(db.PgHeartbeat(pool, __version__), SERVICE, stop),
                "part-wait": waiting.run(pool, pipeline, storage, stop),
                "media-consumer": run_consumer(
                    bus,
                    consumer_spec(config.concurrency),
                    VisionHandler(pipeline),
                    db.FailedJobs(pool),
                    stop,
                ),
            },
        )
    except CommonError as error:
        log.error("vision stopped on an error", error_type=type(error).__name__)  # noqa: TRY400
        return 1
    finally:
        with contextlib.suppress(Exception):
            await llm.aclose()
        await bus.close()
        await pool.close()
