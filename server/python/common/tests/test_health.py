import asyncio
import socket
from types import SimpleNamespace
from typing import Any

import httpx
import pytest
from aiohttp.test_utils import TestClient as AioClient
from aiohttp.test_utils import TestServer as AioServer

from homedeck_common import health
from homedeck_common.health import ReadinessCheck, build_app, nats_check
from homedeck_common.settings import HttpAddr


def check(name: str, result: str | None = None, error: Exception | None = None) -> ReadinessCheck:
    async def run() -> str | None:
        if error:
            raise error
        return result

    return ReadinessCheck(name, run)


async def client_for(checks: list[ReadinessCheck]) -> AioClient[Any, Any]:
    client = AioClient(AioServer(build_app(checks)))
    await client.start_server()
    return client


async def test_healthz_is_ok_without_asking_anything() -> None:
    client = await client_for([check("down", error=RuntimeError())])
    try:
        response = await client.get("/healthz")
        assert response.status == 200
        assert await response.text() == "ok"
    finally:
        await client.close()


async def test_readyz_is_ready_when_every_check_passes() -> None:
    client = await client_for([check("nats"), check("postgres")])
    try:
        response = await client.get("/readyz")
        body = await response.json()
        assert response.status == 200
        assert body == {
            "ready": True,
            "checks": [
                {"name": "nats", "ok": True, "error": None},
                {"name": "postgres", "ok": True, "error": None},
            ],
        }
    finally:
        await client.close()


async def test_one_failing_check_makes_it_503_and_names_the_reason() -> None:
    client = await client_for([check("nats"), check("postgres", result="PostgresError")])
    try:
        response = await client.get("/readyz")
        body = await response.json()
        assert response.status == 503
        assert body["ready"] is False
        assert body["checks"][1] == {"name": "postgres", "ok": False, "error": "PostgresError"}
    finally:
        await client.close()


async def test_a_check_that_raises_is_reported_by_type_only() -> None:
    client = await client_for([check("x", error=ValueError("password=hunter2"))])
    try:
        body = await (await client.get("/readyz")).json()
        assert body["checks"][0]["error"] == "ValueError"
        assert "hunter2" not in str(body)
    finally:
        await client.close()


async def test_a_check_that_hangs_times_out(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(health, "CHECK_TIMEOUT", 0.05)

    async def hang() -> str | None:
        await asyncio.sleep(5)
        return None

    client = await client_for([ReadinessCheck("slow", hang)])
    try:
        response = await client.get("/readyz")
        assert response.status == 503
        assert (await response.json())["checks"][0]["error"] == "timeout"
    finally:
        await client.close()


async def test_no_checks_means_ready() -> None:
    client = await client_for([])
    try:
        assert (await client.get("/readyz")).status == 200
    finally:
        await client.close()


async def test_nats_check_follows_the_connection() -> None:
    bus = SimpleNamespace(is_connected=True)
    item = nats_check(bus)  # pyright: ignore[reportArgumentType]
    assert item.name == "nats"
    assert await item.check() is None
    bus.is_connected = False
    assert await item.check() == "disconnected"


async def test_serve_listens_until_stopped() -> None:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    stop = asyncio.Event()
    task = asyncio.create_task(health.serve(HttpAddr("127.0.0.1", port), [check("a")], stop))
    try:
        response: httpx.Response | None = None
        async with httpx.AsyncClient() as http:
            for _ in range(50):
                try:
                    response = await http.get(f"http://127.0.0.1:{port}/healthz")
                    break
                except httpx.ConnectError:
                    await asyncio.sleep(0.05)
            assert response is not None
            assert response.text == "ok"
    finally:
        stop.set()
        await asyncio.wait_for(task, timeout=10)
