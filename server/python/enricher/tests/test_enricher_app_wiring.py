# pyright: reportPrivateUsage=false
import asyncio
from collections.abc import Callable
from types import SimpleNamespace
from typing import Any

import pytest

from homedeck_common import subjects
from homedeck_enricher import app
from homedeck_enricher.app import _threads


def returns(factory: Callable[[], Any]) -> Callable[..., Any]:
    def call(*_args: Any, **_kwargs: Any) -> Any:
        return factory()

    return call


class Closable:
    def __init__(self, order: list[str], name: str) -> None:
        self._order, self._name = order, name

    async def aclose(self) -> None:
        self._order.append(f"close:{self._name}")

    async def close(self) -> None:
        self._order.append(f"close:{self._name}")


class Wiring:
    def __init__(self, monkeypatch: pytest.MonkeyPatch, exit_code: int = 0) -> None:
        self.order: list[str] = []
        self.specs: dict[str, Any] = {}
        self.checks: list[Any] = []
        self.task_names: list[str] = []
        self.stop: asyncio.Event | None = None
        self.embedder_loaded = False
        order = self.order
        outer = self

        def configure_logging(service: str) -> None:
            order.append(f"logging:{service}")

        monkeypatch.setattr(app, "configure_logging", configure_logging)

        class Env:
            @staticmethod
            def from_env(service: str) -> Any:
                order.append("env")
                return SimpleNamespace(
                    paths=SimpleNamespace(
                        server_toml=lambda: "server.toml", interests_toml=lambda: "interests.toml"
                    ),
                    nats="nats",
                    postgres=lambda: "pg",
                    valkey_url="redis://v",
                    litellm_url="http://l",
                    litellm_key=lambda: "key",
                    http_addr="0.0.0.0:8080",
                )

        class Config:
            @staticmethod
            def load(_path: Any) -> Any:
                order.append("config")
                return SimpleNamespace(relevance=SimpleNamespace(threshold=0.45))

        monkeypatch.setattr(app, "ServiceEnv", Env)
        monkeypatch.setattr(app, "ServerConfig", Config)

        def install(stop: asyncio.Event) -> None:
            order.append("signals")
            outer.stop = stop

        async def connect_pool(_pg: Any, _stop: Any, min_size: int = 1) -> Any:
            order.append("pool")
            return Closable(order, "pool")

        class BusStub:
            @staticmethod
            async def connect(_nats: Any, service: str, _stop: Any) -> Any:
                order.append(f"bus:{service}")
                return Closable(order, "bus")

        monkeypatch.setattr(app, "install_signal_handlers", install)
        monkeypatch.setattr(app, "connect_pool", connect_pool)
        monkeypatch.setattr(app, "Bus", BusStub)

        class EmbedderStub:
            def __init__(self, threads: int | None = None) -> None:
                self.threads = threads

            @property
            def loaded(self) -> bool:
                return outer.embedder_loaded

            async def load(self) -> None:
                order.append("model")
                outer.embedder_loaded = True

        monkeypatch.setattr(app, "Embedder", EmbedderStub)
        monkeypatch.setattr(
            app,
            "EmbeddingCache",
            SimpleNamespace(from_url=returns(lambda: Closable(order, "cache"))),
        )
        monkeypatch.setattr(app, "LlmClient", returns(lambda: Closable(order, "llm")))
        monkeypatch.setattr(app, "PgLocalOnly", returns(object))
        monkeypatch.setattr(app, "FailedJobs", returns(object))
        monkeypatch.setattr(app, "PgHeartbeat", returns(object))

        class ProfileStub:
            def __init__(self, *_args: Any) -> None:
                pass

            async def refresh(self) -> None:
                order.append("profile")

            async def run(self, _stop: Any) -> None:
                return None

        monkeypatch.setattr(app, "ProfileManager", ProfileStub)
        monkeypatch.setattr(app, "RelevanceStage", returns(object))

        class PipelineStub:
            def __init__(self, *_args: Any) -> None:
                self.batcher = SimpleNamespace(run=self._run)

            async def _run(self, _stop: Any) -> None:
                order.append("batcher")

        monkeypatch.setattr(app, "MsgPipeline", PipelineStub)
        monkeypatch.setattr(app, "MsgHandler", returns(lambda: "msg-handler"))
        monkeypatch.setattr(app, "EnrichHandler", returns(lambda: "enrich-handler"))
        monkeypatch.setattr(app, "JobsHandler", returns(lambda: "jobs-handler"))

        class ResponderStub:
            def __init__(self, *_args: Any) -> None:
                pass

            async def run(self, _stop: Any) -> None:
                order.append("rpc")

        monkeypatch.setattr(app, "EmbedResponder", ResponderStub)

        async def run_consumer(
            _bus: Any, spec: Any, handler: Any, _failed: Any, _stop: Any
        ) -> None:
            order.append(f"consumer:{spec.durable}")
            outer.specs[spec.durable] = (spec, handler)

        monkeypatch.setattr(app, "run_consumer", run_consumer)

        async def serve(_addr: Any, checks: Any, stop: asyncio.Event) -> None:
            outer.checks = list(checks)
            await stop.wait()

        async def beat(_sink: Any, service: str, stop: asyncio.Event) -> None:
            order.append(f"heartbeat:{service}")
            await stop.wait()

        monkeypatch.setattr(app, "serve", serve)
        monkeypatch.setattr(app, "heartbeat", SimpleNamespace(run=beat))

        async def run_until_stopped(stop: asyncio.Event, tasks: dict[str, Any]) -> int:
            outer.task_names = list(tasks)
            running = [asyncio.create_task(coro) for coro in tasks.values()]
            await asyncio.sleep(0)
            stop.set()
            await asyncio.gather(*running)
            return exit_code

        monkeypatch.setattr(app, "run_until_stopped", run_until_stopped)


async def test_the_service_starts_in_the_documented_order_and_stops_in_reverse() -> None:
    monkeypatch = pytest.MonkeyPatch()
    try:
        wiring = Wiring(monkeypatch)
        assert await app.run() == 0
    finally:
        monkeypatch.undo()
    order = wiring.order
    assert (
        order.index("logging:enricher")
        < order.index("env")
        < order.index("config")
        < order.index("signals")
    )
    assert order.index("signals") < order.index("pool") < order.index("bus:enricher")
    assert order.index("bus:enricher") < order.index("model") < order.index("profile")
    consumers = [i for i, entry in enumerate(order) if entry.startswith("consumer:")]
    assert len(consumers) == 3
    assert min(consumers) > order.index("profile")
    closing = [entry for entry in order if entry.startswith("close:")]
    assert closing == ["close:llm", "close:cache", "close:bus", "close:pool"]
    assert wiring.task_names == ["health", "heartbeat", "workers"]


async def test_the_consumers_have_the_documented_names_filters_and_limits(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    wiring = Wiring(monkeypatch)
    await app.run()
    msg, msg_handler = wiring.specs["enricher-msg"]
    assert (msg.stream, msg.filter_subjects, msg.concurrency) == (
        "MSG",
        ("msg.ingested.>", "msg.edited.>"),
        32,
    )
    assert msg_handler == "msg-handler"
    enrich, enrich_handler = wiring.specs["enricher-enrich"]
    assert enrich.stream == "ENRICH"
    assert enrich.concurrency == 4
    assert enrich.filter_subjects == (
        subjects.ENRICH_TRANSCRIPT,
        subjects.ENRICH_OCR,
        subjects.ENRICH_VISION,
        subjects.ENRICH_DOCUMENT,
        subjects.ENRICH_LINK,
    )
    assert enrich_handler == "enrich-handler"
    jobs, _ = wiring.specs["enricher-jobs"]
    assert (jobs.stream, jobs.filter_subjects, jobs.ack_wait) == (
        "JOBS",
        ("job.topics",),
        30 * 60.0,
    )


async def test_readiness_covers_postgres_nats_and_the_model(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    wiring = Wiring(monkeypatch)
    await app.run()
    assert [check.name for check in wiring.checks] == ["postgres", "nats", "model"]
    model = wiring.checks[2]
    wiring.embedder_loaded = False
    assert await model.check() == "loading"
    wiring.embedder_loaded = True
    assert await model.check() is None


async def test_a_failing_task_exit_code_is_passed_on_and_everything_is_still_closed(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    wiring = Wiring(monkeypatch, exit_code=1)
    assert await app.run() == 1
    assert [e for e in wiring.order if e.startswith("close:")] == [
        "close:llm",
        "close:cache",
        "close:bus",
        "close:pool",
    ]


@pytest.mark.parametrize(
    ("value", "expected"), [("3", 3), ("", None), ("x", None), ("0", None), ("-2", None)]
)
def test_the_thread_count_comes_from_the_environment(
    value: str, expected: int | None, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("HOMEDECK_EMBED_THREADS", value)
    assert _threads() == expected
