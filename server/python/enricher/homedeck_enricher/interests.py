"""The interests profile (spec §6.8): topics with a description and examples of what is and
is not interesting, from `interests.toml` and from the bot's feedback buttons. Relevance of a
message to a topic is its highest cosine to a positive example, lowered by a margin when a
negative example is closer."""

import asyncio
import hashlib
import tomllib
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Final

import asyncpg
import numpy as np
from numpy.typing import NDArray

from homedeck_common.logging import get_logger, note, process, skipped
from homedeck_common.shutdown import sleep_or_stop
from homedeck_enricher.service import EmbeddingService
from homedeck_enricher.vectors import DIM, Vector, from_literal, to_literal

log = get_logger(__name__)

REFRESH_EVERY: Final = 60.0
NEGATIVE_MARGIN: Final = 0.10
FILL_BATCH: Final = 64
THRESHOLD_KEY: Final = "relevance.threshold"

Matrix = NDArray[np.float32]


@dataclass(frozen=True, slots=True)
class TopicProfile:
    description: str
    positives: Matrix
    negatives: Matrix


@dataclass(frozen=True, slots=True)
class InterestProfile:
    topics: dict[str, TopicProfile] = field(default_factory=dict[str, TopicProfile])

    def scores(self, vector: Vector) -> dict[str, float]:
        out: dict[str, float] = {}
        for name, topic in self.topics.items():
            if topic.positives.shape[0] == 0:
                continue
            positive = float(np.max(topic.positives @ vector))
            score = positive
            if topic.negatives.shape[0] > 0:
                negative = float(np.max(topic.negatives @ vector))
                if negative >= positive:
                    score = positive - NEGATIVE_MARGIN
            out[name] = max(0.0, min(1.0, score))
        return out


def parse_config(text: str) -> list[tuple[str, str, str]]:
    """`(topic, polarity, text)` for every example in the file; a topic's description counts
    as a positive example."""
    data = tomllib.loads(text)
    out: list[tuple[str, str, str]] = []
    for entry in data.get("topic", []):
        name = str(entry.get("name", "")).strip()
        if not name:
            continue
        description = str(entry.get("description", "")).strip()
        if description:
            out.append((name, "positive", description))
        out.extend((name, "positive", str(item).strip()) for item in entry.get("positive", []))
        out.extend((name, "negative", str(item).strip()) for item in entry.get("negative", []))
    return [(topic, polarity, body) for topic, polarity, body in out if body]


def parse_descriptions(text: str) -> dict[str, str]:
    data = tomllib.loads(text)
    return {
        str(entry.get("name", "")).strip(): str(entry.get("description", "")).strip()
        for entry in data.get("topic", [])
        if str(entry.get("name", "")).strip()
    }


class ProfileManager:
    def __init__(
        self,
        pool: "asyncpg.Pool[Any]",
        path: Path,
        service: EmbeddingService,
        config_threshold: float,
    ) -> None:
        self._pool = pool
        self._path = path
        self._service = service
        self._config_threshold = config_threshold
        self._file_digest: str | None = None
        self._descriptions: dict[str, str] = {}
        self.profile = InterestProfile()
        self.threshold = config_threshold

    async def refresh(self) -> None:
        await self._sync_file()
        await self._fill_vectors()
        await self._load()
        await self._load_threshold()

    async def run(self, stop: asyncio.Event) -> None:
        while not await sleep_or_stop(stop, REFRESH_EVERY):
            try:
                await self.refresh()
            except (asyncpg.PostgresError, OSError, RuntimeError) as error:
                log.warning(
                    "refreshing the interests profile failed", error_type=type(error).__name__
                )

    async def _sync_file(self) -> None:
        try:
            raw = await asyncio.to_thread(self._path.read_bytes)
        except FileNotFoundError:
            return
        except OSError as error:
            log.warning("could not read interests.toml", error_type=type(error).__name__)
            return
        digest = hashlib.sha256(raw).hexdigest()
        if digest == self._file_digest:
            return
        try:
            decoded = raw.decode("utf-8")
            desired = set(parse_config(decoded))
            self._descriptions = parse_descriptions(decoded)
        except (tomllib.TOMLDecodeError, UnicodeDecodeError, AttributeError, TypeError) as error:
            log.warning(
                "interests.toml does not parse; the profile keeps its last state",
                error_type=type(error).__name__,
            )
            self._file_digest = digest
            return
        async with (
            process("enricher.interests"),
            self._pool.acquire() as connection,
            connection.transaction(),
        ):
            rows = await connection.fetch(
                "SELECT id, topic, polarity, text FROM interest_examples WHERE source = 'config'"
            )
            present = {(r["topic"], r["polarity"], r["text"]): r["id"] for r in rows}
            stale = [present[key] for key in present if key not in desired]
            if stale:
                await connection.execute(
                    "DELETE FROM interest_examples WHERE id = ANY($1::bigint[])", stale
                )
            fresh = [key for key in desired if key not in present]
            if fresh:
                await connection.executemany(
                    "INSERT INTO interest_examples (topic, polarity, text, source) "
                    "VALUES ($1, $2, $3, 'config') ON CONFLICT (topic, polarity, text) DO NOTHING",
                    fresh,
                )
            note("added", len(fresh))
            note("removed", len(stale))
            if not fresh and not stale:
                skipped()
        self._file_digest = digest

    async def _fill_vectors(self) -> None:
        while True:
            rows = await self._pool.fetch(
                "SELECT id, text FROM interest_examples "
                "WHERE vec IS NULL OR model IS DISTINCT FROM $1 "
                "ORDER BY id LIMIT $2",
                self._service.tag,
                FILL_BATCH,
            )
            if not rows:
                return
            vectors = await self._service.vectors([r["text"] for r in rows])
            async with self._pool.acquire() as connection, connection.transaction():
                await connection.executemany(
                    "UPDATE interest_examples SET vec = $2::text::halfvec, model = $3 "
                    "WHERE id = $1",
                    [
                        (row["id"], to_literal(vector), self._service.tag)
                        for row, vector in zip(rows, vectors, strict=True)
                    ],
                )

    async def _load(self) -> None:
        rows = await self._pool.fetch(
            "SELECT topic, polarity, vec::text AS vec FROM interest_examples "
            "WHERE vec IS NOT NULL AND model = $1",
            self._service.tag,
        )
        grouped: dict[str, dict[str, list[Vector]]] = {}
        for row in rows:
            vector = from_literal(row["vec"])
            if vector.shape[0] != DIM:
                continue
            grouped.setdefault(row["topic"], {"positive": [], "negative": []})[
                "negative" if row["polarity"] == "negative" else "positive"
            ].append(vector)
        topics = {
            name: TopicProfile(
                description=self._descriptions.get(name) or name,
                positives=_matrix(sides["positive"]),
                negatives=_matrix(sides["negative"]),
            )
            for name, sides in grouped.items()
        }
        self.profile = InterestProfile(topics)

    async def _load_threshold(self) -> None:
        value = await self._pool.fetchval(
            "SELECT value FROM settings WHERE key = $1", THRESHOLD_KEY
        )
        if isinstance(value, int | float) and not isinstance(value, bool) and 0.0 <= value <= 1.0:
            self.threshold = float(value)
        else:
            self.threshold = self._config_threshold


def _matrix(vectors: list[Vector]) -> Matrix:
    return np.stack(vectors) if vectors else np.empty((0, DIM), dtype=np.float32)
