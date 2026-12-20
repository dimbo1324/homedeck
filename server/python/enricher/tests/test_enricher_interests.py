# pyright: reportPrivateUsage=false
from pathlib import Path
from typing import Any

import pytest
from enricher_fakes import FakeEmbedder, FakePool, fake_service

from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.interests import ProfileManager, parse_config, parse_descriptions

TOML = """
[[topic]]
name = "banks"
description = "Банки Уругвая"
positive = ["Как открыть счёт", "Комиссия за перевод"]
negative = ["Где купить вино"]

[[topic]]
name = "docs"
description = ""
positive = []
negative = []

[[topic]]
description = "без имени"
"""


def test_the_description_counts_as_a_positive_example() -> None:
    examples = set(parse_config(TOML))
    assert examples == {
        ("banks", "positive", "Банки Уругвая"),
        ("banks", "positive", "Как открыть счёт"),
        ("banks", "positive", "Комиссия за перевод"),
        ("banks", "negative", "Где купить вино"),
    }


def test_descriptions_are_read_by_topic_name() -> None:
    assert parse_descriptions(TOML) == {"banks": "Банки Уругвая", "docs": ""}


def test_blank_examples_are_dropped() -> None:
    assert parse_config('[[topic]]\nname = "t"\npositive = ["  ", "ok"]\n') == [
        ("t", "positive", "ok")
    ]


def test_a_file_that_does_not_parse_raises() -> None:
    import tomllib

    with pytest.raises(tomllib.TOMLDecodeError):
        parse_config("[[topic")


def manager(
    pool: Any, path: Path, cache: EmbeddingCache, threshold: float = 0.45
) -> ProfileManager:
    return ProfileManager(pool, path, fake_service(FakeEmbedder(), cache), threshold)


async def test_the_threshold_comes_from_settings_when_it_is_valid(
    cache: EmbeddingCache, tmp_path: Path
) -> None:
    pool = FakePool({"FROM settings": 0.6})
    profile = manager(pool, tmp_path / "interests.toml", cache)
    await profile._load_threshold()
    assert profile.threshold == 0.6


@pytest.mark.parametrize("bad", [None, "0.6", True, 1.5, -0.1])
async def test_an_invalid_or_missing_setting_falls_back_to_the_file(
    bad: Any, cache: EmbeddingCache, tmp_path: Path
) -> None:
    pool = FakePool({"FROM settings": bad})
    profile = manager(pool, tmp_path / "interests.toml", cache, threshold=0.45)
    profile.threshold = 0.99
    await profile._load_threshold()
    assert profile.threshold == 0.45


async def test_a_missing_file_changes_nothing(cache: EmbeddingCache, tmp_path: Path) -> None:
    pool = FakePool()
    await manager(pool, tmp_path / "absent.toml", cache)._sync_file()
    assert pool.calls == []


async def test_an_unchanged_file_is_not_synchronised_twice(
    cache: EmbeddingCache, tmp_path: Path
) -> None:
    path = tmp_path / "interests.toml"
    path.write_text(TOML, encoding="utf-8")
    pool = FakePool({"FROM interest_examples WHERE source": []})
    profile = manager(pool, path, cache)
    await profile._sync_file()
    first = len(pool.calls)
    await profile._sync_file()
    assert first > 0
    assert len(pool.calls) == first


async def test_a_broken_file_is_remembered_and_keeps_the_last_profile(
    cache: EmbeddingCache, tmp_path: Path
) -> None:
    path = tmp_path / "interests.toml"
    path.write_text("[[topic", encoding="utf-8")
    pool = FakePool()
    profile = manager(pool, path, cache)
    await profile._sync_file()
    await profile._sync_file()
    assert pool.calls == []
