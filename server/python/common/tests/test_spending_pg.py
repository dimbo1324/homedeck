"""The ledger against a real Postgres with the real migration. Marked `integration`, so a plain
`pytest` skips it; run with `HOMEDECK_INTEGRATION=1 pytest -m integration` where Docker exists."""

import asyncio
from collections.abc import AsyncIterator, Iterator
from pathlib import Path
from typing import Any

import pytest

from homedeck_common import db
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import PostgresEnv
from homedeck_common.spending import ChainOutcome, ChainRecord, PgSpending, UsageRecord

pytestmark = pytest.mark.integration
pytest.importorskip("testcontainers")

MIGRATION = (
    Path(__file__).resolve().parents[3]
    / "crates"
    / "server-db"
    / "migrations"
    / "0007_model_spending.sql"
)


@pytest.fixture(scope="module")
def postgres_env() -> Iterator[PostgresEnv]:
    from testcontainers.postgres import PostgresContainer

    with PostgresContainer("postgres:17-alpine") as container:
        yield PostgresEnv(
            host=container.get_container_host_ip(),
            port=int(container.get_exposed_port(5432)),
            user=container.username,
            database=container.dbname,
            password=SecretStr(container.password),
            max_connections=8,
        )


@pytest.fixture
async def pool(postgres_env: PostgresEnv) -> AsyncIterator[Any]:
    created = await db.connect_pool(postgres_env)
    async with created.acquire() as connection:
        await connection.execute("DROP TABLE IF EXISTS model_spending, model_chain_days")
        await connection.execute(MIGRATION.read_text(encoding="utf-8"))
    yield created
    await created.close()


def usage(day: str, alias: str, model: str, tokens_in: int, tokens_out: int) -> UsageRecord:
    return UsageRecord(day, alias, model, tokens_in, tokens_out, False)


async def test_the_day_total_adds_up_over_the_models_that_answered(pool: Any) -> None:
    ledger = PgSpending(pool)
    await ledger.add_usage(usage("2026-12-21", "smart", "gemini", 10, 5))
    await ledger.add_usage(usage("2026-12-21", "smart", "groq", 20, 1))
    await ledger.add_usage(usage("2026-12-21", "small", "lite", 7, 7))
    await ledger.add_usage(usage("2026-12-22", "smart", "gemini", 1000, 0))
    assert await ledger.used_tokens("2026-12-21", "smart") == 36
    assert await ledger.used_tokens("2026-12-21", "small") == 14
    assert await ledger.used_tokens("2026-12-22", "smart") == 1000
    assert await ledger.used_tokens("2026-12-23", "smart") == 0


async def test_concurrent_adds_are_all_counted(pool: Any) -> None:
    ledger = PgSpending(pool)
    await asyncio.gather(
        *(ledger.add_usage(usage("2026-12-21", "smart", "gemini", 3, 2)) for _ in range(40))
    )
    assert await ledger.used_tokens("2026-12-21", "smart") == 200
    assert await pool.fetchval("SELECT calls FROM model_spending") == 40


async def test_an_estimated_reply_is_counted_and_marked(pool: Any) -> None:
    ledger = PgSpending(pool)
    await ledger.add_usage(UsageRecord("2026-12-21", "smart", "gemini", 6, 4, True))
    await ledger.add_usage(usage("2026-12-21", "smart", "gemini", 1, 1))
    row = await pool.fetchrow(
        "SELECT calls, estimated_calls, estimated_tokens FROM model_spending"
    )
    assert (row["calls"], row["estimated_calls"], row["estimated_tokens"]) == (2, 1, 10)


async def test_the_chain_keeps_a_count_and_the_last_instant_of_each_outcome(pool: Any) -> None:
    ledger = PgSpending(pool)
    for outcome in (
        ChainOutcome.CLEAN,
        ChainOutcome.CLEAN,
        ChainOutcome.EXHAUSTED,
        ChainOutcome.DEGRADED,
        ChainOutcome.REFUSED,
    ):
        await ledger.note_chain(ChainRecord("2026-12-21", "smart", outcome))
    row = await pool.fetchrow("SELECT * FROM model_chain_days WHERE alias = 'smart'")
    assert (row["clean"], row["degraded"], row["exhausted"], row["refused"]) == (2, 1, 1, 1)
    assert row["last_clean_at"] is not None
    assert row["last_exhausted_at"] is not None
