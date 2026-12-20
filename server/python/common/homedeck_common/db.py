"""Postgres for the Python services on the `core` network: the pool, the failed-job sink,
the heartbeat and the event de-duplication table. The schema is owned by
`crates/server-db/migrations/`; nothing here changes it."""

import asyncio
import json
from typing import Any

import asyncpg

from homedeck_common.errors import DatabaseError
from homedeck_common.logging import get_logger
from homedeck_common.settings import PostgresEnv
from homedeck_common.shutdown import sleep_or_stop

log = get_logger(__name__)

MAX_CONNECT_DELAY = 15.0
MAX_ERROR_CHARS = 2000


async def _init_connection(connection: "asyncpg.Connection[Any]") -> None:
    for kind in ("json", "jsonb"):
        await connection.set_type_codec(
            kind, encoder=json.dumps, decoder=json.loads, schema="pg_catalog"
        )


async def connect_pool(
    pg: PostgresEnv, stop: asyncio.Event | None = None, min_size: int = 1
) -> "asyncpg.Pool[Any]":
    """Creates the pool, retrying while Postgres is still starting. Gives up only when `stop`
    is set."""
    delay = 1.0
    while True:
        try:
            pool = await asyncpg.create_pool(
                host=pg.host,
                port=pg.port,
                user=pg.user,
                password=pg.password.expose(),
                database=pg.database,
                min_size=min(min_size, pg.max_connections),
                max_size=pg.max_connections,
                command_timeout=30,
                init=_init_connection,
            )
        except (OSError, asyncpg.CannotConnectNowError, asyncpg.PostgresConnectionError) as error:
            log.warning(
                "Postgres not reachable yet", error_type=type(error).__name__, retry_in_s=delay
            )
            if stop is not None and await sleep_or_stop(stop, delay):
                raise DatabaseError("stopped while connecting to Postgres") from error
            if stop is None:
                await asyncio.sleep(delay)
            delay = min(delay * 2, MAX_CONNECT_DELAY)
            continue
        if pool is None:  # pyright: ignore[reportUnnecessaryComparison]
            raise DatabaseError("Postgres pool was not created")
        log.info("connected to Postgres", host=pg.host, database=pg.database)
        return pool


async def ping(pool: "asyncpg.Pool[Any]") -> str | None:
    """A `/readyz` check: `None` when Postgres answers, else a short reason."""
    try:
        await pool.fetchval("SELECT 1", timeout=2)
    except (OSError, asyncpg.PostgresError, TimeoutError) as error:
        return type(error).__name__
    return None


class FailedJobs:
    """The sink for a job that failed for good: one `failed_jobs` row."""

    def __init__(self, pool: "asyncpg.Pool[Any]") -> None:
        self._pool = pool

    async def record(
        self, stream: str, subject: str, payload: bytes, error: str, attempts: int
    ) -> None:
        try:
            body: Any = json.loads(payload)
        except ValueError:
            body = None
        try:
            await self._pool.execute(
                "INSERT INTO failed_jobs (stream, subject, payload, error, attempts) "
                "VALUES ($1, $2, $3::jsonb, $4, $5)",
                stream,
                subject,
                body,
                error[:MAX_ERROR_CHARS],
                attempts,
            )
        except (OSError, asyncpg.PostgresError) as exc:
            log.error("could not write failed_jobs", error_type=type(exc).__name__)  # noqa: TRY400


class PgHeartbeat:
    """Heartbeat sink for a service on the `core` network (spec F-SCH-2)."""

    def __init__(self, pool: "asyncpg.Pool[Any]", version: str) -> None:
        self._pool = pool
        self._version = version

    async def beat(self, service: str) -> None:
        await self._pool.execute(
            "INSERT INTO heartbeat (service, at, version) VALUES ($1, now(), $2) "
            "ON CONFLICT (service) DO UPDATE "
            "SET at = GREATEST(heartbeat.at, EXCLUDED.at), version = EXCLUDED.version",
            service,
            self._version,
        )


async def seen(pool: "asyncpg.Pool[Any]", consumer: str, event_id: str) -> bool:
    """Whether the event was already marked handled (`first_time` has run for it)."""
    found = await pool.fetchval(
        "SELECT 1 FROM event_dedup WHERE consumer = $1 AND event_id = $2", consumer, event_id
    )
    return found is not None


async def first_time(pool: "asyncpg.Pool[Any]", consumer: str, event_id: str) -> bool:
    """Records the event; `False` when it was already recorded (a redelivery)."""
    status: str = await pool.execute(
        "INSERT INTO event_dedup (consumer, event_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        consumer,
        event_id,
    )
    return status.endswith(" 1")


async def forget(pool: "asyncpg.Pool[Any]", consumer: str, event_id: str) -> None:
    await pool.execute(
        "DELETE FROM event_dedup WHERE consumer = $1 AND event_id = $2", consumer, event_id
    )


async def prune(pool: "asyncpg.Pool[Any]") -> int:
    status: str = await pool.execute(
        "DELETE FROM event_dedup WHERE at < now() - interval '90 days'"
    )
    return int(status.rsplit(" ", 1)[-1])
