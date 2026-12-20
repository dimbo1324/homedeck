"""Fakes shared by the enricher's tests: a pool that records its calls, an embedder that
needs no model, a bus that keeps what it publishes."""

from __future__ import annotations

import hashlib
from collections.abc import Callable
from contextlib import asynccontextmanager
from types import SimpleNamespace
from typing import Any

import numpy as np

DIM = 1024


def basis(index: int) -> np.ndarray:
    vector = np.zeros(DIM, dtype=np.float32)
    vector[index] = 1.0
    return vector


def mix(cosine: float, towards: int, away: int = 2) -> np.ndarray:
    """A unit vector whose cosine with `basis(towards)` is `cosine` and which is otherwise
    orthogonal to every other basis vector except `away`."""
    vector = np.zeros(DIM, dtype=np.float32)
    vector[towards] = cosine
    vector[away] = float(np.sqrt(max(0.0, 1.0 - cosine * cosine)))
    return vector


def vector_for(text: str) -> np.ndarray:
    seed = int.from_bytes(hashlib.sha256(text.encode()).digest()[:8], "little")
    vector = np.random.default_rng(seed).standard_normal(DIM).astype(np.float32)
    return (vector / np.linalg.norm(vector)).astype(np.float32)


class FakeEmbedder:
    tag = "bge-m3"

    def __init__(self, fail: bool = False) -> None:
        self.calls: list[list[str]] = []
        self.fail = fail
        self.loaded = True

    async def embed(self, texts: list[str]) -> list[np.ndarray]:
        self.calls.append(list(texts))
        if self.fail:
            raise RuntimeError("model failure")
        return [vector_for(text) for text in texts]


class FakeConnection:
    def __init__(self, pool: FakePool) -> None:
        self._pool = pool

    @asynccontextmanager
    async def transaction(self):  # noqa: ANN201
        yield self

    async def executemany(self, sql: str, records: list[tuple[Any, ...]]) -> None:
        self._pool.calls.append(("executemany", sql, records))

    async def execute(self, sql: str, *args: Any) -> str:
        self._pool.calls.append(("execute", sql, args))
        return "OK"

    async def fetch(self, sql: str, *args: Any) -> list[Any]:
        return await self._pool.fetch(sql, *args)

    async def fetchval(self, sql: str, *args: Any) -> Any:
        return await self._pool.fetchval(sql, *args)


class FakePool:
    """Records every call; `answers` maps a SQL fragment to what `fetchval`/`fetch` return."""

    def __init__(self, answers: dict[str, Any] | None = None) -> None:
        self.calls: list[tuple[str, str, Any]] = []
        self.answers = answers or {}

    def _answer(self, sql: str) -> Any:
        for fragment, value in self.answers.items():
            if fragment in sql:
                return value() if isinstance(value, Callable) else value
        return None

    @asynccontextmanager
    async def acquire(self):  # noqa: ANN201
        yield FakeConnection(self)

    async def fetchval(self, sql: str, *args: Any) -> Any:
        self.calls.append(("fetchval", sql, args))
        return self._answer(sql)

    async def fetch(self, sql: str, *args: Any) -> list[Any]:
        self.calls.append(("fetch", sql, args))
        return self._answer(sql) or []

    async def fetchrow(self, sql: str, *args: Any) -> Any:
        self.calls.append(("fetchrow", sql, args))
        return self._answer(sql)

    async def execute(self, sql: str, *args: Any) -> str:
        self.calls.append(("execute", sql, args))
        return "OK"

    def with_prefix(self, kind: str, fragment: str = "") -> list[tuple[str, str, Any]]:
        return [call for call in self.calls if call[0] == kind and fragment in call[1]]


class FakeBus:
    source = "enricher"

    def __init__(self, fail: Exception | None = None) -> None:
        self.published: list[tuple[str, Any]] = []
        self.fail = fail

    async def publish(self, subject: str, envelope: Any) -> None:
        if self.fail is not None:
            raise self.fail
        self.published.append((subject, envelope))


class FakeLookup:
    def __init__(self, local: bool = False) -> None:
        self.local = local

    async def any_local_only(self, chat_ids: Any) -> bool:
        return self.local

    async def any_local_only_anywhere(self) -> bool:
        return self.local


def fake_service(embedder: FakeEmbedder, cache: Any) -> Any:
    from homedeck_enricher.service import EmbeddingService  # noqa: PLC0415

    return EmbeddingService(embedder, cache)  # type: ignore[arg-type]


def profile_stub(profile: Any, threshold: float = 0.45) -> Any:
    return SimpleNamespace(profile=profile, threshold=threshold)
