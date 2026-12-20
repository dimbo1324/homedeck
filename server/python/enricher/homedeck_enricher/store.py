"""The `embeddings` table. Vectors travel as pgvector text literals cast through `text`, so
no codec is needed on the pool's connections."""

from dataclasses import dataclass
from datetime import datetime
from typing import Any

import asyncpg

from homedeck_enricher.vectors import Vector, from_literal, to_literal

_UPSERT = (
    "INSERT INTO embeddings (chat_id, msg_id, kind, date, model, text_sha256, vec) "
    "VALUES ($1, $2, $3, $4, $5, $6, $7::text::halfvec) "
    "ON CONFLICT (chat_id, msg_id, kind) DO UPDATE SET "
    "date = EXCLUDED.date, model = EXCLUDED.model, text_sha256 = EXCLUDED.text_sha256, "
    "vec = EXCLUDED.vec, created_at = now()"
)

Pool = "asyncpg.Pool[Any]"


@dataclass(frozen=True, slots=True)
class EmbeddingRow:
    chat_id: int
    msg_id: int
    kind: str
    date: datetime
    model: str
    sha256: str
    vector: Vector


async def existing(
    pool: "asyncpg.Pool[Any]", keys: list[tuple[int, int]], kind: str
) -> dict[tuple[int, int], tuple[str, str]]:
    """`(text_sha256, model)` of the embeddings that already exist for these messages."""
    if not keys:
        return {}
    rows = await pool.fetch(
        "SELECT e.chat_id, e.msg_id, e.text_sha256, e.model FROM embeddings e "
        "JOIN unnest($1::bigint[], $2::bigint[]) AS q(chat_id, msg_id) "
        "ON e.chat_id = q.chat_id AND e.msg_id = q.msg_id WHERE e.kind = $3",
        [chat for chat, _ in keys],
        [msg for _, msg in keys],
        kind,
    )
    return {(r["chat_id"], r["msg_id"]): (r["text_sha256"], r["model"]) for r in rows}


async def vector_of_same_text(pool: "asyncpg.Pool[Any]", text_hash: int, model: str) -> Vector | None:
    """The text embedding of any message with the same exact-copy hash: an exact duplicate
    takes its vector instead of computing one."""
    literal = await pool.fetchval(
        "SELECT e.vec::text FROM messages m "
        "JOIN embeddings e ON e.chat_id = m.chat_id AND e.msg_id = m.msg_id AND e.kind = 'text' "
        "WHERE m.text_hash = $1 AND e.model = $2 LIMIT 1",
        text_hash,
        model,
    )
    return from_literal(literal) if isinstance(literal, str) else None


async def upsert(pool: "asyncpg.Pool[Any]", rows: list[EmbeddingRow]) -> None:
    if not rows:
        return
    records = [
        (r.chat_id, r.msg_id, r.kind, r.date, r.model, r.sha256, to_literal(r.vector))
        for r in rows
    ]
    async with pool.acquire() as connection, connection.transaction():
        await connection.executemany(_UPSERT, records)


async def delete_text(pool: "asyncpg.Pool[Any]", chat_id: int, msg_id: int) -> None:
    await pool.execute(
        "DELETE FROM embeddings WHERE chat_id = $1 AND msg_id = $2 AND kind = 'text'",
        chat_id,
        msg_id,
    )
