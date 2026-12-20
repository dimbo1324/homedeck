"""`GET /healthz` (the process is alive) and `GET /readyz` (its dependencies answer), on every
service (spec §9.2.6)."""

import asyncio
from collections.abc import Awaitable, Callable, Sequence
from dataclasses import dataclass

from aiohttp import web

from homedeck_common.bus import Bus
from homedeck_common.logging import get_logger
from homedeck_common.settings import HttpAddr

log = get_logger(__name__)

CHECK_TIMEOUT = 3.0


@dataclass(frozen=True, slots=True)
class ReadinessCheck:
    """One dependency `/readyz` asks about: `check` returns `None` when it is fine, else a
    short reason (never a secret or a payload)."""

    name: str
    check: Callable[[], Awaitable[str | None]]


def nats_check(bus: Bus) -> ReadinessCheck:
    async def check() -> str | None:
        return None if bus.is_connected else "disconnected"

    return ReadinessCheck("nats", check)


async def _run_check(item: ReadinessCheck) -> dict[str, object]:
    try:
        error = await asyncio.wait_for(item.check(), timeout=CHECK_TIMEOUT)
    except TimeoutError:
        error = "timeout"
    except Exception as exc:
        error = type(exc).__name__
    return {"name": item.name, "ok": error is None, "error": error}


def build_app(checks: Sequence[ReadinessCheck]) -> web.Application:
    async def healthz(_request: web.Request) -> web.Response:
        return web.Response(text="ok")

    async def readyz(_request: web.Request) -> web.Response:
        results = list(await asyncio.gather(*(_run_check(item) for item in checks)))
        ready = all(result["ok"] for result in results)
        return web.json_response(
            {"ready": ready, "checks": results}, status=200 if ready else 503
        )

    app = web.Application()
    app.router.add_get("/healthz", healthz)
    app.router.add_get("/readyz", readyz)
    return app


async def serve(addr: HttpAddr, checks: Sequence[ReadinessCheck], stop: asyncio.Event) -> None:
    """Serves the health routes until `stop` is set, then lets in-flight requests finish."""
    runner = web.AppRunner(build_app(checks), access_log=None, shutdown_timeout=5.0)
    await runner.setup()
    try:
        site = web.TCPSite(runner, host=addr.host, port=addr.port)
        await site.start()
        log.info("HTTP listening", addr=str(addr))
        await stop.wait()
    finally:
        await runner.cleanup()
