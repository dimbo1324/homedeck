import os
from collections.abc import AsyncIterator, Iterator
from pathlib import Path
from typing import Any

import asyncpg
import pytest
from enricher_fakes import FakeEmbedder
from fakeredis import FakeAsyncRedis

from homedeck_common.db import connect_pool
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import PostgresEnv
from homedeck_enricher.cache import EmbeddingCache

MIGRATIONS = Path(__file__).resolve().parents[2].parent / "crates" / "server-db" / "migrations"


def pytest_configure(config: pytest.Config) -> None:
    config.addinivalue_line(
        "markers", "integration: needs Docker (testcontainers); skipped by default"
    )


def pytest_collection_modifyitems(config: pytest.Config, items: list[pytest.Item]) -> None:
    if os.environ.get("HOMEDECK_INTEGRATION") == "1":
        return
    skip = pytest.mark.skip(reason="integration test: set HOMEDECK_INTEGRATION=1 (needs Docker)")
    for item in items:
        if "integration" in item.keywords:
            item.add_marker(skip)


@pytest.fixture
async def cache() -> AsyncIterator[EmbeddingCache]:
    client = FakeAsyncRedis()
    yield EmbeddingCache(client, "bge-m3")
    await client.aclose()


@pytest.fixture
def embedder() -> FakeEmbedder:
    return FakeEmbedder()


@pytest.fixture(scope="session")
def postgres_container() -> Iterator[Any]:
    from testcontainers.postgres import PostgresContainer

    with PostgresContainer(
        "pgvector/pgvector:pg17", username="postgres", password="postgres", dbname="postgres"
    ) as container:
        yield container


@pytest.fixture
async def pool(postgres_container: Any) -> AsyncIterator["asyncpg.Pool[Any]"]:
    """A fresh database per test: a copy of an empty one with the migrations applied."""
    host = postgres_container.get_container_host_ip()
    port = int(postgres_container.get_exposed_port(5432))
    admin = await asyncpg.connect(
        host=host, port=port, user="postgres", password="postgres", database="postgres"
    )
    name = f"t_{os.urandom(6).hex()}"
    await admin.execute(f'CREATE DATABASE "{name}"')
    await admin.close()
    env = PostgresEnv(
        host=host,
        port=port,
        user="postgres",
        database=name,
        password=SecretStr("postgres"),
        max_connections=4,
    )
    created = await connect_pool(env)
    async with created.acquire() as connection:
        for path in sorted(MIGRATIONS.glob("*.sql")):
            await connection.execute(path.read_text(encoding="utf-8"))
    yield created
    await created.close()
