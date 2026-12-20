# pyright: reportPrivateUsage=false
import numpy as np
import pytest
from enricher_fakes import DIM, FakeEmbedder, fake_service, vector_for

from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.embedder import CHUNK, Embedder
from homedeck_enricher.textrules import MAX_EMBED_CHARS, text_sha256


class FakeModel:
    def __init__(self) -> None:
        self.calls: list[list[str]] = []

    def encode(self, texts: list[str], **kwargs: object) -> np.ndarray:
        self.calls.append(list(texts))
        assert kwargs["normalize_embeddings"] is True
        return np.stack([vector_for(text) for text in texts])


async def test_the_model_must_be_loaded_first() -> None:
    embedder = Embedder()
    assert not embedder.loaded
    with pytest.raises(RuntimeError):
        await embedder.embed(["text"])


async def test_an_empty_list_needs_no_model() -> None:
    assert await Embedder().embed([]) == []


async def test_long_lists_are_chunked_in_order_and_texts_are_clipped() -> None:
    embedder = Embedder()
    model = FakeModel()
    embedder._model = model
    texts = [f"text {n}" for n in range(CHUNK * 2 + 3)] + ["x" * (MAX_EMBED_CHARS + 500)]
    vectors = await embedder.embed(texts)
    assert len(vectors) == len(texts)
    assert [len(call) for call in model.calls] == [CHUNK, CHUNK, 4]
    assert np.allclose(vectors[3], vector_for("text 3"))
    assert len(model.calls[-1][-1]) == MAX_EMBED_CHARS
    assert vectors[0].shape == (DIM,)


async def test_the_service_asks_the_cache_before_the_model(
    cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    service = fake_service(embedder, cache)
    await cache.put_many({text_sha256("кэшированный"): vector_for("кэшированный")})
    vectors = await service.vectors(["кэшированный", "новый"])
    assert embedder.calls == [["новый"]]
    assert np.allclose(vectors[0], vector_for("кэшированный"), atol=1e-3)
    assert np.allclose(vectors[1], vector_for("новый"))
    assert text_sha256("новый") in await cache.get_many([text_sha256("новый")])


async def test_equal_texts_are_embedded_once(cache: EmbeddingCache, embedder: FakeEmbedder) -> None:
    service = fake_service(embedder, cache)
    vectors = await service.vectors(["Один и тот же", "один  и тот же"])
    assert embedder.calls == [["Один и тот же"]]
    assert np.allclose(vectors[0], vectors[1])


async def test_the_service_reports_the_models_tag_and_state(
    cache: EmbeddingCache, embedder: FakeEmbedder
) -> None:
    service = fake_service(embedder, cache)
    assert service.tag == "bge-m3"
    assert service.loaded
