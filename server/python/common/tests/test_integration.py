"""Tests against real containers (Postgres, NATS with JetStream). Marked `integration`, so a
plain `pytest` skips them; run with `pytest -m integration` where Docker exists."""

import asyncio
import contextlib
import json
from collections.abc import AsyncIterator, Iterator
from typing import Any

import pytest

from homedeck_common import db, gpu_lock, subjects
from homedeck_common.bus import Bus, ConsumerSpec, Delivery, HandlerRetry, run_consumer
from homedeck_common.errors import GpuBusyError
from homedeck_common.events import Alert, AlertLevel
from homedeck_common.privacy import (
    LocalModelUnavailableError,
    ModelAlias,
    PgLocalOnly,
    Scope,
    check,
)
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import NatsEnv, PostgresEnv

pytestmark = pytest.mark.integration
pytest.importorskip("testcontainers")

TABLES = """
CREATE TABLE heartbeat (service text PRIMARY KEY, at timestamptz NOT NULL, version text);
CREATE TABLE failed_jobs (
    id bigserial PRIMARY KEY, stream text NOT NULL, subject text NOT NULL, payload jsonb,
    error text NOT NULL, attempts integer NOT NULL, at timestamptz NOT NULL DEFAULT now(),
    retried_at timestamptz);
CREATE TABLE event_dedup (
    consumer text NOT NULL, event_id text NOT NULL, at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (consumer, event_id));
CREATE TABLE chats (chat_id bigint PRIMARY KEY, local_only boolean NOT NULL DEFAULT false);
"""


@pytest.fixture(scope="module")
def postgres_env() -> Iterator[PostgresEnv]:
    from testcontainers.postgres import PostgresContainer

    with PostgresContainer("pgvector/pgvector:pg17") as container:
        yield PostgresEnv(
            host=container.get_container_host_ip(),
            port=int(container.get_exposed_port(5432)),
            user=container.username,
            database=container.dbname,
            password=SecretStr(container.password),
            max_connections=4,
        )


@pytest.fixture
async def pool(postgres_env: PostgresEnv) -> AsyncIterator[Any]:
    created = await db.connect_pool(postgres_env)
    async with created.acquire() as connection:
        await connection.execute("DROP TABLE IF EXISTS heartbeat, failed_jobs, event_dedup, chats")
        await connection.execute(TABLES)
    yield created
    await created.close()


@pytest.fixture(scope="module")
def nats_url() -> Iterator[str]:
    from testcontainers.core.container import DockerContainer
    from testcontainers.core.waiting_utils import wait_for_logs

    container = DockerContainer("nats:2.11").with_command("-js").with_exposed_ports(4222)
    with container:
        wait_for_logs(container, "Server is ready")
        yield f"nats://{container.get_container_host_ip()}:{container.get_exposed_port(4222)}"


@pytest.fixture
async def bus(nats_url: str) -> AsyncIterator[Bus]:
    connected = await Bus.connect(NatsEnv(nats_url, None, None), "test", asyncio.Event())
    js = connected.jetstream
    for spec in subjects.ALL_STREAMS:
        with contextlib.suppress(Exception):
            await js.delete_stream(spec.name)
        await js.add_stream(name=spec.name, subjects=list(spec.subjects))  # pyright: ignore[reportUnknownMemberType]
    with contextlib.suppress(Exception):
        await js.delete_key_value(subjects.LOCKS_BUCKET)
    await js.create_key_value(bucket=subjects.LOCKS_BUCKET, history=1)  # pyright: ignore[reportUnknownMemberType]
    yield connected
    await connected.close()


class TestPostgres:
    async def test_failed_jobs_heartbeat_and_dedup_round_trip(self, pool: Any) -> None:
        await db.FailedJobs(pool).record("MSG", "msg.ingested.1", b'{"a": 1}', "boom", 5)
        row = await pool.fetchrow("SELECT * FROM failed_jobs")
        assert (row["stream"], row["subject"], row["attempts"]) == ("MSG", "msg.ingested.1", 5)
        assert row["payload"] == {"a": 1}

        beat = db.PgHeartbeat(pool, "0.1.0")
        await beat.beat("bot")
        await beat.beat("bot")
        assert await pool.fetchval("SELECT count(*) FROM heartbeat") == 1

        assert not await db.seen(pool, "c", "e1")
        assert await db.first_time(pool, "c", "e1") is True
        assert await db.first_time(pool, "c", "e1") is False
        assert await db.seen(pool, "c", "e1")
        await db.forget(pool, "c", "e1")
        assert not await db.seen(pool, "c", "e1")
        await db.first_time(pool, "c", "old")
        await pool.execute("UPDATE event_dedup SET at = now() - interval '91 days'")
        assert await db.prune(pool) == 1
        assert await db.ping(pool) is None

    @pytest.mark.usefixtures("with_local_model")
    async def test_privacy_lookup_against_the_real_table(self, pool: Any) -> None:
        await pool.execute("INSERT INTO chats VALUES (1, false), (2, true)")
        lookup = PgLocalOnly(pool)
        assert (await check(ModelAlias.SMART, Scope.chats([1]), lookup)).alias is ModelAlias.SMART
        assert (
            await check(ModelAlias.SMART, Scope.chats([1, 2]), lookup)
        ).alias is ModelAlias.SMART_LOCAL
        assert (
            await check(ModelAlias.SMART, Scope.chats([1, 99]), lookup)
        ).alias is ModelAlias.SMART_LOCAL
        assert (
            await check(ModelAlias.SMART, Scope.all_chats(), lookup)
        ).alias is ModelAlias.SMART_LOCAL

    @pytest.mark.usefixtures("without_local_model")
    async def test_without_a_local_model_a_private_chat_is_refused(self, pool: Any) -> None:
        await pool.execute("INSERT INTO chats VALUES (1, false), (2, true)")
        lookup = PgLocalOnly(pool)
        assert (await check(ModelAlias.SMART, Scope.chats([1]), lookup)).alias is ModelAlias.SMART
        for scope in [Scope.chats([1, 2]), Scope.chats([1, 99]), Scope.all_chats()]:
            with pytest.raises(LocalModelUnavailableError):
                await check(ModelAlias.SMART, scope, lookup)


class TestNats:
    async def test_a_published_event_reaches_the_consumer_and_is_acked(self, bus: Bus) -> None:
        seen: list[str] = []
        stop = asyncio.Event()

        async def handler(delivery: Delivery) -> None:
            seen.append(delivery.subject)
            stop.set()

        await bus.emit(
            "digest.draft",
            "digest.draft",
            Alert(level=AlertLevel.INFO, code="c", service="s", message="m"),
        )
        spec = ConsumerSpec.new("DIGEST", "it-digest", "digest.>")
        await asyncio.wait_for(run_consumer(bus, spec, handler, db_sink(), stop), timeout=20)
        assert seen == ["digest.draft"]
        info = await bus.jetstream.consumer_info("DIGEST", "it-digest")
        assert info.num_ack_pending == 0

    async def test_a_duplicate_event_id_is_dropped_by_the_server(self, bus: Bus) -> None:
        from homedeck_common.events import Envelope

        alert = Alert(level=AlertLevel.INFO, code="c", service="s", message="m")
        envelope = Envelope[Alert].with_id("same-id", "digest.draft", "test", alert)
        await bus.publish("digest.draft", envelope)
        await bus.publish("digest.draft", envelope)
        info = await bus.jetstream.stream_info("DIGEST")
        assert info.state.messages == 1

    async def test_a_job_that_always_retries_ends_in_the_failed_sink_with_an_alert(
        self, bus: Bus, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(subjects, "BACKOFF", (0.1, 0.1, 0.1, 0.1))
        attempts = 0
        sink = db_sink()
        stop = asyncio.Event()

        async def handler(delivery: Delivery) -> None:
            nonlocal attempts
            attempts += 1
            raise HandlerRetry("later")

        async def watch() -> None:
            while not sink.records:  # noqa: ASYNC110
                await asyncio.sleep(0.05)
            stop.set()

        await bus.emit(
            "digest.draft",
            "digest.draft",
            Alert(level=AlertLevel.INFO, code="c", service="s", message="m"),
        )
        spec = ConsumerSpec.new("DIGEST", "it-retry", "digest.>")
        watcher = asyncio.create_task(watch())
        await asyncio.wait_for(run_consumer(bus, spec, handler, sink, stop), timeout=30)
        await watcher
        assert attempts == subjects.MAX_DELIVER
        assert sink.records[0][4] == subjects.MAX_DELIVER
        info = await bus.jetstream.stream_info("ALERT")
        assert info.state.messages == 1

    async def test_core_request_reply(self, bus: Bus) -> None:
        from homedeck_common.events import EmbedReply, EmbedRequest

        async def answer(msg: Any) -> None:
            await msg.respond(json.dumps({"model": "m", "dim": 1, "vectors": [[1.0]]}).encode())

        await bus.client.subscribe(subjects.RPC_EMBED, cb=answer)  # pyright: ignore[reportUnknownMemberType]
        reply = await bus.request(subjects.RPC_EMBED, EmbedRequest(texts=["a"]), EmbedReply, 5.0)
        assert reply.vectors == [[1.0]]

    async def test_the_gpu_lock_is_exclusive_and_released(self, bus: Bus) -> None:
        first = await gpu_lock.try_acquire(bus, "transcriber")
        with pytest.raises(GpuBusyError) as raised:
            await gpu_lock.try_acquire(bus, "vision")
        assert raised.value.holder == "transcriber"
        await first.release()
        second = await gpu_lock.try_acquire(bus, "vision")
        await second.release()


class _Sink:
    def __init__(self) -> None:
        self.records: list[tuple[str, str, bytes, str, int]] = []

    async def record(
        self, stream: str, subject: str, payload: bytes, error: str, attempts: int
    ) -> None:
        self.records.append((stream, subject, payload, error, attempts))


def db_sink() -> _Sink:
    return _Sink()
