from pathlib import Path
from typing import Any

import pytest
from enricher_fakes import FakeEmbedder, fake_service

from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.interests import ProfileManager

FIRST = """
[[topic]]
name = "banks"
description = "Банки Уругвая"
positive = ["Как открыть счёт"]
negative = ["Где купить вино"]
"""

SECOND = """
[[topic]]
name = "banks"
description = "Банки Уругвая"
positive = ["Комиссия за перевод"]
negative = ["Где купить вино"]
"""


async def rows(pool: Any) -> set[tuple[str, str, str, str]]:
    found = await pool.fetch("SELECT topic, polarity, text, source FROM interest_examples")
    return {(r["topic"], r["polarity"], r["text"], r["source"]) for r in found}


@pytest.mark.integration
async def test_the_file_is_synchronised_embedded_and_resynchronised_on_change(
    pool: Any, cache: EmbeddingCache, tmp_path: Path
) -> None:
    path = tmp_path / "interests.toml"
    path.write_text(FIRST, encoding="utf-8")
    embedder = FakeEmbedder()
    manager = ProfileManager(pool, path, fake_service(embedder, cache), 0.45)
    await manager.refresh()
    assert await rows(pool) == {
        ("banks", "positive", "Банки Уругвая", "config"),
        ("banks", "positive", "Как открыть счёт", "config"),
        ("banks", "negative", "Где купить вино", "config"),
    }
    assert await pool.fetchval("SELECT count(*) FROM interest_examples WHERE vec IS NULL") == 0
    profile = manager.profile.topics["banks"]
    assert profile.positives.shape == (2, 1024)
    assert profile.negatives.shape == (1, 1024)
    assert profile.description == "Банки Уругвая"

    embedded = sum(len(call) for call in embedder.calls)
    await manager.refresh()
    assert sum(len(call) for call in embedder.calls) == embedded

    path.write_text(SECOND, encoding="utf-8")
    await manager.refresh()
    texts = {text for _, _, text, _ in await rows(pool)}
    assert "Как открыть счёт" not in texts
    assert "Комиссия за перевод" in texts


@pytest.mark.integration
async def test_feedback_examples_survive_a_file_change_and_get_their_vectors(
    pool: Any, cache: EmbeddingCache, tmp_path: Path
) -> None:
    path = tmp_path / "interests.toml"
    path.write_text(FIRST, encoding="utf-8")
    await pool.execute(
        "INSERT INTO interest_examples (topic, polarity, text, source) "
        "VALUES ('banks', 'positive', 'пример из кнопки', 'feedback')"
    )
    manager = ProfileManager(pool, path, fake_service(FakeEmbedder(), cache), 0.45)
    await manager.refresh()
    path.write_text(SECOND, encoding="utf-8")
    await manager.refresh()
    assert ("banks", "positive", "пример из кнопки", "feedback") in await rows(pool)
    assert await pool.fetchval(
        "SELECT vec IS NOT NULL FROM interest_examples WHERE source = 'feedback'"
    )
    assert manager.profile.topics["banks"].positives.shape[0] == 3


@pytest.mark.integration
async def test_the_threshold_setting_overrides_the_file(
    pool: Any, cache: EmbeddingCache, tmp_path: Path
) -> None:
    manager = ProfileManager(
        pool, tmp_path / "absent.toml", fake_service(FakeEmbedder(), cache), 0.45
    )
    await manager.refresh()
    assert manager.threshold == 0.45
    await pool.execute(
        "INSERT INTO settings (key, value) VALUES ('relevance.threshold', '0.7'::jsonb)"
    )
    await manager.refresh()
    assert manager.threshold == 0.7
