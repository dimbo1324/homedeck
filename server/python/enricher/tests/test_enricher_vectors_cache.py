# pyright: reportPrivateUsage=false
import numpy as np
import pytest
from enricher_fakes import DIM, vector_for
from hypothesis import given
from hypothesis import strategies as st
from redis.exceptions import RedisError

from homedeck_common import cache_keys
from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.vectors import (
    from_cache_bytes,
    from_literal,
    normalise,
    to_cache_bytes,
    to_literal,
)


def test_a_literal_is_a_bracketed_comma_list() -> None:
    literal = to_literal(np.array([0.5, -1.0, 0.0], dtype=np.float32))
    assert literal == "[0.5,-1,0]"


def test_a_literal_round_trips_within_print_precision() -> None:
    vector = vector_for("текст")
    back = from_literal(to_literal(vector))
    assert back.shape == (DIM,)
    assert np.allclose(back, vector, atol=1e-5)


def test_postgres_spacing_and_brackets_are_read() -> None:
    assert from_literal(" [1,2.5, -3] ").tolist() == [1.0, 2.5, -3.0]


@given(st.lists(st.floats(-1, 1, width=32), min_size=1, max_size=20))
def test_literals_round_trip_for_any_floats(values: list[float]) -> None:
    vector = np.array(values, dtype=np.float32)
    assert np.allclose(from_literal(to_literal(vector)), vector, atol=1e-5)


def test_the_cache_form_is_float16_and_round_trips_closely() -> None:
    vector = vector_for("a")
    data = to_cache_bytes(vector)
    assert len(data) == DIM * 2
    restored = from_cache_bytes(data)
    assert restored is not None
    assert np.allclose(restored, vector, atol=1e-3)


def test_a_cache_value_of_the_wrong_size_is_a_miss() -> None:
    assert from_cache_bytes(b"\x00" * 10) is None


def test_normalising_gives_unit_length_and_keeps_zero() -> None:
    assert float(
        np.linalg.norm(normalise(np.array([3.0, 4.0], dtype=np.float32)))
    ) == pytest.approx(1.0)
    assert normalise(np.zeros(3, dtype=np.float32)).tolist() == [0.0, 0.0, 0.0]


async def test_a_vector_is_cached_under_the_documented_key_for_ninety_days(
    cache: EmbeddingCache,
) -> None:
    await cache.put_many({"abc": vector_for("a")})
    client = cache._client
    assert await client.exists("emb:bge-m3:abc") == 1
    assert cache_keys.embedding("bge-m3", "abc") == "emb:bge-m3:abc"
    ttl = await client.ttl("emb:bge-m3:abc")
    assert cache_keys.EMBEDDING_TTL - 5 <= ttl <= cache_keys.EMBEDDING_TTL


async def test_hits_come_back_and_misses_are_absent(cache: EmbeddingCache) -> None:
    await cache.put_many({"a": vector_for("a"), "b": vector_for("b")})
    found = await cache.get_many(["a", "missing", "b"])
    assert set(found) == {"a", "b"}
    assert np.allclose(found["a"], vector_for("a"), atol=1e-3)
    assert await cache.get_many([]) == {}


async def test_an_unreachable_cache_is_a_miss_not_an_error(
    cache: EmbeddingCache, monkeypatch: pytest.MonkeyPatch
) -> None:
    async def broken(*_args: object, **_kwargs: object) -> None:
        raise RedisError("down")

    monkeypatch.setattr(cache._client, "mget", broken)
    assert await cache.get_many(["a"]) == {}

    def pipeline_down(**_kwargs: object) -> None:
        raise RedisError("down")

    monkeypatch.setattr(cache._client, "pipeline", pipeline_down)
    await cache.put_many({"a": vector_for("a")})


async def test_the_model_name_is_part_of_the_key(cache: EmbeddingCache) -> None:
    await cache.put_many({"abc": vector_for("a")})
    other = EmbeddingCache(cache._client, "other-model")
    assert await other.get_many(["abc"]) == {}
