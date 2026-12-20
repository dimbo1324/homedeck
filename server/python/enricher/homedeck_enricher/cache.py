"""The embedding cache in Valkey: `emb:<model>:<sha256(normalised text)>`, 90 days (spec §5.5).
A cache that cannot be reached is a cache that misses: embedding goes on without it."""

from redis.asyncio import Redis
from redis.exceptions import RedisError

from homedeck_common import cache_keys
from homedeck_common.logging import get_logger
from homedeck_enricher.vectors import Vector, from_cache_bytes, to_cache_bytes

log = get_logger(__name__)


class EmbeddingCache:
    def __init__(self, client: "Redis", model: str) -> None:
        self._client = client
        self._model = model

    @classmethod
    def from_url(cls, url: str, model: str) -> "EmbeddingCache":
        client = Redis.from_url(url, decode_responses=False, socket_timeout=3)  # pyright: ignore[reportUnknownMemberType]
        return cls(client, model)

    async def aclose(self) -> None:
        await self._client.aclose()

    def _key(self, sha256: str) -> str:
        return cache_keys.embedding(self._model, sha256)

    async def get_many(self, hashes: list[str]) -> dict[str, Vector]:
        if not hashes:
            return {}
        try:
            values = await self._client.mget([self._key(sha) for sha in hashes])
        except (RedisError, OSError, TimeoutError) as error:
            log.warning("embedding cache read failed", error_type=type(error).__name__)
            return {}
        found: dict[str, Vector] = {}
        for sha, value in zip(hashes, values, strict=True):
            if isinstance(value, bytes):
                vector = from_cache_bytes(value)
                if vector is not None:
                    found[sha] = vector
        return found

    async def put_many(self, items: dict[str, Vector]) -> None:
        if not items:
            return
        try:
            async with self._client.pipeline(transaction=False) as pipe:
                for sha, vector in items.items():
                    pipe.set(self._key(sha), to_cache_bytes(vector), ex=cache_keys.EMBEDDING_TTL)
                await pipe.execute()
        except (RedisError, OSError, TimeoutError) as error:
            log.warning("embedding cache write failed", error_type=type(error).__name__)
