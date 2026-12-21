"""Pictures and documents whose file is in a storage part that is not online. They stay
`deferred` with the reason `part_offline` and are taken up again here as soon as their part is
back: never failed, never dropped (docs/storage-parts.md, "Names that leave the disk")."""

import asyncio
from collections.abc import Callable
from typing import Any

import asyncpg

from homedeck_common.bus import HandlerFatal, HandlerRetry
from homedeck_common.errors import BusError
from homedeck_common.events import MediaJob
from homedeck_common.logging import get_logger, note, process, skipped
from homedeck_common.shutdown import sleep_or_stop
from homedeck_common.storage import FIRST_PART, Storage, StorageError, parse_media_path
from homedeck_vision import store
from homedeck_vision.pipeline import OCR_ATTEMPTS, Pipeline

log = get_logger(__name__)

CHECK_EVERY = 60.0
LOOK_AT = 200
#: Nobody redelivers these jobs, so a failure of the engine on this attempt is final.
FINAL_ATTEMPT = OCR_ATTEMPTS


def part_is_back(storage: Storage, job: MediaJob) -> bool:
    """Whether the part the file is in is online now. A path that names no part, or a part the
    registry does not know, counts as ready, so that the job runs and is failed for what it
    is instead of waiting for ever."""
    try:
        number, _relative = parse_media_path(job.file_path)
    except StorageError:
        return True
    if number != FIRST_PART and storage.registry.part(number) is None:
        return True
    return storage.is_online(number)


async def resume(
    pool: "asyncpg.Pool[Any]",
    pipeline: Pipeline,
    storage: Callable[[], Storage],
    stop: asyncio.Event,
) -> int:
    """Runs the waiting jobs whose part is back, oldest first, and returns how many ended."""
    try:
        current = await asyncio.to_thread(storage)
    except StorageError:
        log.warning("the storage registry cannot be read; the waiting files stay")
        return 0
    away = [e.number for e in current.registry.parts if not current.is_online(e.number)]
    try:
        waiting = await store.waiting_for_part(pool, LOOK_AT, away)
    except (asyncpg.PostgresError, OSError) as error:
        log.warning("could not read the files waiting for a part", error_type=type(error).__name__)
        return 0
    if not waiting:
        return 0
    ready = [job for job in waiting if part_is_back(current, job)]
    ended = 0
    async with process("vision.part_resume", level="info" if ready else "debug"):
        for job in ready:
            if stop.is_set():
                break
            try:
                await pipeline.run(job, FINAL_ATTEMPT)
            except HandlerFatal:
                ended += 1
            except (HandlerRetry, asyncpg.PostgresError, OSError, BusError) as error:
                log.warning(
                    "a waiting file could not run; will try again",
                    chat_id=job.chat_id,
                    msg_id=job.msg_id,
                    error_type=type(error).__name__,
                )
                break
            else:
                ended += 1
        note("ready", len(ready))
        note("jobs", ended)
        if ended == 0:
            skipped()
    return ended


async def run(
    pool: "asyncpg.Pool[Any]",
    pipeline: Pipeline,
    storage: Callable[[], Storage],
    stop: asyncio.Event,
) -> None:
    while not await sleep_or_stop(stop, CHECK_EVERY):
        await resume(pool, pipeline, storage, stop)
