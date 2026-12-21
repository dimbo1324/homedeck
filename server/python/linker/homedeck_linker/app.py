"""Wiring: logging, configuration, the bus, the consumer, the heartbeat and the health server,
stopped together and in order (the browser is closed last of what the work needs)."""

import asyncio
from importlib import metadata

from homedeck_common import heartbeat, shutdown
from homedeck_common.bus import Bus, ConsumerSpec, run_consumer
from homedeck_common.errors import CommonError
from homedeck_common.health import ReadinessCheck, nats_check, serve
from homedeck_common.logging import get_logger
from homedeck_common.settings import ServerConfig, ServiceEnv
from homedeck_common.subjects import LINK_FOUND, STREAM_LINK, Consumers
from homedeck_linker import SERVICE
from homedeck_linker.browser import Renderer
from homedeck_linker.fetcher import SafeFetcher
from homedeck_linker.limiter import DomainLimiter
from homedeck_linker.processor import Processor
from homedeck_linker.robots import Robots
from homedeck_linker.service import FailedSink, LinkHandler

CONCURRENCY = 4

log = get_logger(__name__)


def _version() -> str:
    try:
        return metadata.version("homedeck-linker")
    except metadata.PackageNotFoundError:
        return "0.0.0"


async def main() -> int:
    try:
        env = ServiceEnv.from_env(SERVICE)
        config = ServerConfig.load(env.paths.server_toml())
    except CommonError as error:
        log.error("configuration is not usable", error=str(error))  # noqa: TRY400
        return 2
    settings = config.linker
    if settings.youtube_audio:
        log.info("linker.youtube_audio is set; the linker still never downloads media")

    log.info(
        "configured",
        concurrency=CONCURRENCY,
        per_domain_interval_s=settings.per_domain_interval_s,
        max_text_chars=settings.max_text_chars,
    )
    stop = asyncio.Event()
    shutdown.install_signal_handlers(stop)
    bus = await Bus.connect(env.nats, SERVICE, stop)
    fetcher = SafeFetcher(settings, DomainLimiter(settings.per_domain_interval_s))
    renderer = Renderer(fetcher)
    processor = Processor(settings, fetcher, Robots(fetcher), renderer)
    spec = ConsumerSpec.new(STREAM_LINK.name, Consumers.LINKER, LINK_FOUND).with_concurrency(
        CONCURRENCY
    )
    checks = [
        nats_check(bus),
        ReadinessCheck("browser", renderer.readiness),
    ]
    try:
        return await shutdown.run_until_stopped(
            stop,
            {
                "consumer": run_consumer(
                    bus, spec, LinkHandler(bus, processor), FailedSink(bus), stop
                ),
                "heartbeat": heartbeat.run(heartbeat.BusHeartbeat(bus, _version()), SERVICE, stop),
                "health": serve(env.http_addr, checks, stop),
            },
        )
    finally:
        await renderer.close()
        await fetcher.close()
        await bus.close()
