# pyright: reportPrivateUsage=false
import asyncio
from pathlib import Path
from typing import Any

import asyncpg
import numpy as np
import pytest
from enricher_fakes import FakeEmbedder, FakePool, basis, fake_service

from homedeck_enricher import interests
from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.interests import ProfileManager
from homedeck_enricher.vectors import to_literal


def manager(
    pool: FakePool, cache: EmbeddingCache, embedder: FakeEmbedder | None = None
) -> tuple[ProfileManager, FakeEmbedder]:
    embedder = embedder or FakeEmbedder()
    return ProfileManager(pool, Path("absent.toml"), fake_service(embedder, cache), 0.45), embedder  # pyright: ignore[reportArgumentType]


async def test_examples_without_a_vector_are_embedded_in_batches_until_none_are_left(
    cache: EmbeddingCache,
) -> None:
    batches: list[list[dict[str, Any]]] = [
        [{"id": 1, "text": "первый пример"}, {"id": 2, "text": "второй пример"}],
        [{"id": 3, "text": "третий пример"}],
        [],
    ]
    pool = FakePool({"vec IS NULL OR": lambda: batches.pop(0)})
    profile, embedder = manager(pool, cache)
    await profile._fill_vectors()
    assert embedder.calls == [["первый пример", "второй пример"], ["третий пример"]]
    updates = pool.with_prefix("executemany", "UPDATE interest_examples")
    assert [[record[0] for record in call[2]] for call in updates] == [[1, 2], [3]]
    assert all(
        record[2] == "bge-m3" and record[1].startswith("[")
        for call in updates
        for record in call[2]
    )
    fetches = pool.with_prefix("fetch", "vec IS NULL")
    assert fetches[0][2] == ("bge-m3", interests.FILL_BATCH)


async def test_nothing_to_fill_makes_no_embedding_and_no_update(cache: EmbeddingCache) -> None:
    pool = FakePool({"vec IS NULL OR": []})
    profile, embedder = manager(pool, cache)
    await profile._fill_vectors()
    assert embedder.calls == []
    assert pool.with_prefix("executemany") == []


async def test_stored_vectors_become_positive_and_negative_matrices_per_topic(
    cache: EmbeddingCache,
) -> None:
    rows = [
        {"topic": "banks", "polarity": "positive", "vec": to_literal(basis(0))},
        {"topic": "banks", "polarity": "positive", "vec": to_literal(basis(1))},
        {"topic": "banks", "polarity": "negative", "vec": to_literal(basis(2))},
        {"topic": "banks", "polarity": "positive", "vec": "[1,2,3]"},
        {"topic": "docs", "polarity": "positive", "vec": to_literal(basis(3))},
    ]
    pool = FakePool({"vec IS NOT NULL": rows})
    profile, _ = manager(pool, cache)
    profile._descriptions = {"banks": "Банки Уругвая"}
    await profile._load()
    banks, docs = profile.profile.topics["banks"], profile.profile.topics["docs"]
    assert banks.positives.shape == (2, 1024)
    assert banks.negatives.shape == (1, 1024)
    assert np.allclose(banks.positives[1], basis(1))
    assert banks.description == "Банки Уругвая"
    assert docs.description == "docs"
    assert docs.negatives.shape == (0, 1024)
    assert pool.with_prefix("fetch", "vec IS NOT NULL")[0][2] == ("bge-m3",)


async def test_an_empty_table_gives_an_empty_profile(cache: EmbeddingCache) -> None:
    profile, _ = manager(FakePool({"vec IS NOT NULL": []}), cache)
    await profile._load()
    assert profile.profile.topics == {}


async def test_refresh_runs_file_sync_then_filling_then_loading_then_the_threshold(
    cache: EmbeddingCache, monkeypatch: pytest.MonkeyPatch
) -> None:
    profile, _ = manager(FakePool(), cache)
    order: list[str] = []
    for name in ("_sync_file", "_fill_vectors", "_load", "_load_threshold"):

        async def step(label: str = name) -> None:
            order.append(label)

        monkeypatch.setattr(profile, name, step)
    await profile.refresh()
    assert order == ["_sync_file", "_fill_vectors", "_load", "_load_threshold"]


async def test_the_background_loop_survives_a_failed_refresh_and_stops_on_request(
    cache: EmbeddingCache, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(interests, "REFRESH_EVERY", 0.01)
    profile, _ = manager(FakePool(), cache)
    calls = 0
    stop = asyncio.Event()

    async def refresh() -> None:
        nonlocal calls
        calls += 1
        if calls == 1:
            raise asyncpg.PostgresError("down")
        if calls >= 3:
            stop.set()

    monkeypatch.setattr(profile, "refresh", refresh)
    await asyncio.wait_for(profile.run(stop), timeout=5)
    assert calls == 3
