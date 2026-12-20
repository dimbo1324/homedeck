# pyright: reportPrivateUsage=false, reportPrivateImportUsage=false
import asyncio
import json
from typing import Any

import asyncpg
import pytest
from common_helpers import captured_logs

from homedeck_common import db
from homedeck_common.errors import DatabaseError
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import PostgresEnv

PG = PostgresEnv("h", 5433, "u", "d", SecretStr("pw"), 4)


class FakePool:
    def __init__(self) -> None:
        self.executed: list[tuple[str, tuple[Any, ...]]] = []
        self.status = "INSERT 0 1"
        self.value: Any = 1
        self.error: Exception | None = None
        self.closed = False

    async def execute(self, query: str, *args: Any) -> str:
        if self.error:
            raise self.error
        self.executed.append((query, args))
        return self.status

    async def fetchval(self, query: str, *args: Any, timeout: float | None = None) -> Any:  # noqa: ASYNC109
        if self.error:
            raise self.error
        self.executed.append((query, args))
        return self.value


class TestConnectPool:
    async def test_it_passes_the_environment_to_asyncpg(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        seen: dict[str, Any] = {}
        sentinel = object()

        async def create_pool(**kwargs: Any) -> object:
            seen.update(kwargs)
            return sentinel

        monkeypatch.setattr(db.asyncpg, "create_pool", create_pool)
        assert await db.connect_pool(PG) is sentinel
        assert (seen["host"], seen["port"], seen["user"], seen["database"]) == ("h", 5433, "u", "d")
        assert seen["password"] == "pw"
        assert seen["max_size"] == 4
        assert seen["min_size"] == 1
        assert seen["init"] is db._init_connection

    async def test_min_size_never_exceeds_max(self, monkeypatch: pytest.MonkeyPatch) -> None:
        seen: dict[str, Any] = {}

        async def create_pool(**kwargs: Any) -> object:
            seen.update(kwargs)
            return object()

        monkeypatch.setattr(db.asyncpg, "create_pool", create_pool)
        await db.connect_pool(PostgresEnv("h", 1, "u", "d", SecretStr("p"), 2), min_size=10)
        assert seen["min_size"] == 2

    async def test_it_retries_while_postgres_starts_and_never_logs_the_password(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        attempts = 0

        async def create_pool(**kwargs: Any) -> object:
            nonlocal attempts
            attempts += 1
            if attempts == 1:
                raise OSError("refused")
            if attempts == 2:
                raise asyncpg.CannotConnectNowError("starting")
            return object()

        async def never_stopped(stop: asyncio.Event, seconds: float) -> bool:
            return False

        monkeypatch.setattr(db.asyncpg, "create_pool", create_pool)
        monkeypatch.setattr(db, "sleep_or_stop", never_stopped)
        with captured_logs(monkeypatch, db) as entries:
            await db.connect_pool(PG, asyncio.Event())
        assert attempts == 3
        assert "pw" not in str(entries)

    async def test_stopping_gives_up(self, monkeypatch: pytest.MonkeyPatch) -> None:
        async def create_pool(**kwargs: Any) -> object:
            raise OSError

        async def stopped(stop: asyncio.Event, seconds: float) -> bool:
            return True

        monkeypatch.setattr(db.asyncpg, "create_pool", create_pool)
        monkeypatch.setattr(db, "sleep_or_stop", stopped)
        with pytest.raises(DatabaseError, match="stopped"):
            await db.connect_pool(PG, asyncio.Event())

    async def test_without_a_stop_event_it_sleeps_between_attempts(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        calls = 0
        slept: list[float] = []

        async def create_pool(**kwargs: Any) -> object:
            nonlocal calls
            calls += 1
            if calls == 1:
                raise OSError
            return object()

        async def fake_sleep(seconds: float) -> None:
            slept.append(seconds)

        monkeypatch.setattr(db.asyncpg, "create_pool", create_pool)
        monkeypatch.setattr(db.asyncio, "sleep", fake_sleep)
        await db.connect_pool(PG)
        assert slept == [1.0]

    async def test_a_pool_that_is_none_is_an_error(self, monkeypatch: pytest.MonkeyPatch) -> None:
        async def create_pool(**kwargs: Any) -> None:
            return None

        monkeypatch.setattr(db.asyncpg, "create_pool", create_pool)
        with pytest.raises(DatabaseError):
            await db.connect_pool(PG)

    async def test_connections_get_json_codecs(self) -> None:
        calls: list[tuple[str, Any]] = []

        class Connection:
            async def set_type_codec(self, kind: str, **kwargs: Any) -> None:
                calls.append((kind, kwargs))

        await db._init_connection(Connection())  # pyright: ignore[reportArgumentType]
        assert [c[0] for c in calls] == ["json", "jsonb"]
        assert calls[0][1]["encoder"] is json.dumps
        assert calls[0][1]["schema"] == "pg_catalog"


class TestPing:
    async def test_none_when_postgres_answers(self) -> None:
        assert await db.ping(FakePool()) is None  # pyright: ignore[reportArgumentType]

    @pytest.mark.parametrize("error", [OSError(), TimeoutError(), asyncpg.PostgresError()])
    async def test_the_error_type_when_it_does_not(self, error: Exception) -> None:
        pool = FakePool()
        pool.error = error
        assert await db.ping(pool) == type(error).__name__  # pyright: ignore[reportArgumentType]


class TestFailedJobs:
    async def test_the_job_is_written_with_its_json_payload(self) -> None:
        pool = FakePool()
        await db.FailedJobs(pool).record("MSG", "msg.ingested.1", b'{"a": 1}', "boom", 5)  # pyright: ignore[reportArgumentType]
        query, args = pool.executed[0]
        assert "INSERT INTO failed_jobs" in query
        assert args == ("MSG", "msg.ingested.1", {"a": 1}, "boom", 5)

    async def test_a_payload_that_is_not_json_is_stored_as_null(self) -> None:
        pool = FakePool()
        await db.FailedJobs(pool).record("S", "s", b"\xff\xfe", "e", 1)  # pyright: ignore[reportArgumentType]
        assert pool.executed[0][1][2] is None

    async def test_a_long_error_is_cut(self) -> None:
        pool = FakePool()
        await db.FailedJobs(pool).record("S", "s", b"{}", "x" * 5000, 1)  # pyright: ignore[reportArgumentType]
        assert len(pool.executed[0][1][3]) == db.MAX_ERROR_CHARS

    async def test_a_database_error_is_logged_not_raised(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        pool = FakePool()
        pool.error = asyncpg.PostgresError()
        with captured_logs(monkeypatch, db) as entries:
            await db.FailedJobs(pool).record("S", "s", b"{}", "e", 1)  # pyright: ignore[reportArgumentType]
        assert entries
        assert entries[0]["log_level"] == "error"


class TestHeartbeatAndDedup:
    async def test_the_heartbeat_upserts_one_row_per_service(self) -> None:
        pool = FakePool()
        await db.PgHeartbeat(pool, "0.1.0").beat("bot")  # pyright: ignore[reportArgumentType]
        query, args = pool.executed[0]
        assert "ON CONFLICT (service) DO UPDATE" in query
        assert "GREATEST" in query
        assert args == ("bot", "0.1.0")

    async def test_seen(self) -> None:
        pool = FakePool()
        pool.value = 1
        assert await db.seen(pool, "c", "e") is True  # pyright: ignore[reportArgumentType]
        pool.value = None
        assert await db.seen(pool, "c", "e") is False  # pyright: ignore[reportArgumentType]

    @pytest.mark.parametrize(("status", "first"), [("INSERT 0 1", True), ("INSERT 0 0", False)])
    async def test_first_time(self, status: str, first: bool) -> None:
        pool = FakePool()
        pool.status = status
        assert await db.first_time(pool, "c", "e") is first  # pyright: ignore[reportArgumentType]
        assert pool.executed[0][1] == ("c", "e")

    async def test_forget_and_prune(self) -> None:
        pool = FakePool()
        await db.forget(pool, "c", "e")  # pyright: ignore[reportArgumentType]
        assert "DELETE FROM event_dedup" in pool.executed[0][0]
        pool.status = "DELETE 7"
        assert await db.prune(pool) == 7  # pyright: ignore[reportArgumentType]
