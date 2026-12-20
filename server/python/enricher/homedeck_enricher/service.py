"""Embedding texts with the Valkey cache in front of the model."""

from homedeck_enricher.cache import EmbeddingCache
from homedeck_enricher.embedder import Embedder
from homedeck_enricher.textrules import text_sha256
from homedeck_enricher.vectors import Vector


class EmbeddingService:
    def __init__(self, embedder: Embedder, cache: EmbeddingCache) -> None:
        self._embedder = embedder
        self._cache = cache

    @property
    def tag(self) -> str:
        return self._embedder.tag

    @property
    def loaded(self) -> bool:
        return self._embedder.loaded

    async def cached(self, hashes: list[str]) -> dict[str, Vector]:
        return await self._cache.get_many(hashes)

    async def compute(self, texts_by_hash: dict[str, str]) -> dict[str, Vector]:
        """Runs the model on texts the cache did not have, and caches the results."""
        if not texts_by_hash:
            return {}
        hashes = list(texts_by_hash)
        vectors = await self._embedder.embed([texts_by_hash[sha] for sha in hashes])
        computed = dict(zip(hashes, vectors, strict=True))
        await self._cache.put_many(computed)
        return computed

    async def vectors(self, texts: list[str]) -> list[Vector]:
        """One vector per text, in order: from the cache when it has one."""
        hashes = [text_sha256(text) for text in texts]
        found = await self.cached(list(dict.fromkeys(hashes)))
        missing: dict[str, str] = {}
        for sha, text in zip(hashes, texts, strict=True):
            if sha not in found:
                missing.setdefault(sha, text)
        found.update(await self.compute(missing))
        return [found[sha] for sha in hashes]
