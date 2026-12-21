"""`message_media` and `media_blobs` as the vision service uses them. The schema is owned by
`crates/server-db/migrations/`."""

from dataclasses import dataclass
from typing import Any

import asyncpg

from homedeck_common.events import MediaJob, MediaType
from homedeck_common.storage import PART_OFFLINE_REASON

_UPSERT_STATE = """
INSERT INTO message_media
    (chat_id, msg_id, date, type, mime, file_path, sha256, size, status, text, description,
     model, processed_at, error)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::text, $10, $11, $12,
        CASE WHEN $9::text = 'done' THEN now() END, $13)
ON CONFLICT (chat_id, msg_id) DO UPDATE SET
    status = EXCLUDED.status,
    text = CASE WHEN EXCLUDED.status = 'done' THEN EXCLUDED.text ELSE message_media.text END,
    description = CASE WHEN EXCLUDED.status = 'done'
                       THEN COALESCE(EXCLUDED.description, message_media.description)
                       ELSE message_media.description END,
    model = CASE WHEN EXCLUDED.status = 'done' THEN EXCLUDED.model ELSE message_media.model END,
    processed_at = CASE WHEN EXCLUDED.status = 'done' THEN now()
                        ELSE message_media.processed_at END,
    error = EXCLUDED.error,
    attempts = message_media.attempts + CASE WHEN EXCLUDED.status = 'failed' THEN 1 ELSE 0 END,
    sha256 = COALESCE(message_media.sha256, EXCLUDED.sha256),
    file_path = COALESCE(message_media.file_path, EXCLUDED.file_path),
    updated_at = now()
"""

_UPSERT_BLOB = """
INSERT INTO media_blobs (sha256, kind, text, description, lang, pages, model, processed_at)
VALUES ($1, $2, $3, $4, NULL, $5, $6, now())
ON CONFLICT (sha256) DO UPDATE SET
    kind = EXCLUDED.kind, text = EXCLUDED.text, description = EXCLUDED.description,
    pages = EXCLUDED.pages, model = EXCLUDED.model, processed_at = now()
"""


@dataclass(frozen=True, slots=True)
class Blob:
    kind: str
    text: str | None
    description: str | None
    pages: int | None
    model: str | None


@dataclass(frozen=True, slots=True)
class AlbumMember:
    msg_id: int
    file_path: str
    description: str | None


async def blob(pool: "asyncpg.Pool[Any]", sha256: str) -> Blob | None:
    """The result already made for this file content (F-VI-6): kinds `ocr`, `vision`,
    `document`. A `transcript` row is somebody else's and does not count."""
    row = await pool.fetchrow(
        "SELECT kind, text, description, pages, model FROM media_blobs "
        "WHERE sha256 = $1 AND kind IN ('ocr', 'vision', 'document')",
        sha256,
    )
    if row is None:
        return None
    return Blob(row["kind"], row["text"], row["description"], row["pages"], row["model"])


async def _set_state(
    conn: Any,  # a pool, a connection or a pooled connection: all have `execute`
    job: MediaJob,
    status: str,
    text: str | None,
    description: str | None,
    model: str | None,
    error: str | None,
) -> None:
    await conn.execute(
        _UPSERT_STATE,
        job.chat_id,
        job.msg_id,
        job.date,
        job.media_type.value,
        job.mime,
        job.file_path,
        job.sha256,
        job.size,
        status,
        text,
        description,
        model,
        error,
    )


async def finish(
    pool: "asyncpg.Pool[Any]",
    job: MediaJob,
    *,
    kind: str,
    text: str | None,
    description: str | None,
    pages: int | None,
    model: str,
    save_blob: bool,
    note: str | None = None,
) -> None:
    """The result to the message and, for a fresh one, to the blob table, together. `note` is
    the visible reason when part of the result is missing (the `error` column of a done row)."""
    async with pool.acquire() as conn, conn.transaction():
        if save_blob:
            await conn.execute(_UPSERT_BLOB, job.sha256, kind, text, description, pages, model)
        await _set_state(conn, job, "done", text, description, model, note)


async def mark(pool: "asyncpg.Pool[Any]", job: MediaJob, status: str, reason: str) -> None:
    """`failed` or `skipped`, with the reason (never a text from the file)."""
    await _set_state(pool, job, status, None, None, None, reason[:500])


async def wait_for_part(pool: "asyncpg.Pool[Any]", job: MediaJob) -> None:
    """The file is in a storage part that is not online: the row waits as `deferred` with the
    reason, is never failed, and `waiting_for_part` hands it out again."""
    await _set_state(pool, job, "deferred", None, None, None, PART_OFFLINE_REASON)


async def waiting_for_part(
    pool: "asyncpg.Pool[Any]", limit: int, offline: list[int]
) -> list[MediaJob]:
    """Up to `limit` pictures and documents waiting for a part to come back, oldest first. The
    recordings that wait for the same reason are the transcriber's. Rows of the parts in
    `offline` are left out of the selection itself, so that many rows of a part that stays away
    never crowd out those of a part that is back."""
    rows = await pool.fetch(
        "SELECT mm.chat_id, mm.msg_id, mm.date, mm.type, mm.mime, mm.file_path, mm.sha256, "
        "mm.size, m.grouped_id FROM message_media mm "
        "LEFT JOIN messages m ON m.chat_id = mm.chat_id AND m.msg_id = mm.msg_id "
        "AND m.date = mm.date "
        "WHERE mm.status = 'deferred' AND mm.error = $1 AND mm.type IN ('photo', 'document') "
        "AND mm.file_path IS NOT NULL AND mm.sha256 IS NOT NULL "
        "AND hd_media_part(mm.file_path) <> ALL($3::int[]) "
        "ORDER BY mm.date, mm.msg_id LIMIT $2",
        PART_OFFLINE_REASON,
        limit,
        offline,
    )
    return [
        MediaJob(
            chat_id=row["chat_id"],
            msg_id=row["msg_id"],
            date=row["date"],
            media_type=MediaType.parse(row["type"]),
            file_path=row["file_path"],
            sha256=row["sha256"],
            mime=row["mime"],
            size=row["size"],
            grouped_id=row["grouped_id"],
        )
        for row in rows
    ]


async def description_of(pool: "asyncpg.Pool[Any]", chat_id: int, msg_id: int) -> str | None:
    value = await pool.fetchval(
        "SELECT description FROM message_media WHERE chat_id = $1 AND msg_id = $2",
        chat_id,
        msg_id,
    )
    return value if isinstance(value, str) and value.strip() else None


async def album(pool: "asyncpg.Pool[Any]", chat_id: int, grouped_id: int) -> list[AlbumMember]:
    """The saved photos of one album, in message order."""
    rows = await pool.fetch(
        "SELECT mm.msg_id, mm.file_path, mm.description FROM messages m "
        "JOIN message_media mm ON mm.chat_id = m.chat_id AND mm.msg_id = m.msg_id "
        "WHERE m.chat_id = $1 AND m.grouped_id = $2 AND mm.type = 'photo' "
        "AND mm.file_path IS NOT NULL ORDER BY mm.msg_id",
        chat_id,
        grouped_id,
    )
    return [AlbumMember(r["msg_id"], r["file_path"], r["description"]) for r in rows]


async def share_description(
    pool: "asyncpg.Pool[Any]", chat_id: int, msg_ids: list[int], description: str, model: str
) -> None:
    """The album's description on every member that has none yet; each member's own job
    finishes it (status, blob, event) when it runs."""
    await pool.execute(
        "UPDATE message_media SET description = $3, model = COALESCE(model, $4), "
        "updated_at = now() "
        "WHERE chat_id = $1 AND msg_id = ANY($2::bigint[]) AND description IS NULL",
        chat_id,
        msg_ids,
        description,
        model,
    )
