"""One job from the MEDIA stream to a result (spec §6.5): OCR, a picture description when the
rules ask for one, the text of a document. Writes first, then publishes, then the consumer
acknowledges.
"""

import asyncio
from collections.abc import Callable
from pathlib import Path
from typing import Any

import asyncpg
from pydantic import BaseModel
from pytesseract import TesseractError, TesseractNotFoundError

from homedeck_common import gpu_lock, subjects
from homedeck_common.bus import Bus, HandlerFatal, HandlerRetry
from homedeck_common.errors import BusError
from homedeck_common.events import (
    DocumentDone,
    Envelope,
    FailedDone,
    MediaJob,
    MediaRef,
    MediaType,
    OcrDone,
    VisionDone,
    enrich_subject,
    message_event_id,
)
from homedeck_common.llm import LlmError, SpendingRefusedError
from homedeck_common.logging import get_logger, note, process, skipped
from homedeck_common.privacy import LocalModelUnavailableError, PrivacyError
from homedeck_common.shutdown import sleep_or_stop
from homedeck_common.storage import PART_OFFLINE_REASON, Storage, StorageError
from homedeck_vision import documents, ocr, store
from homedeck_vision.config import VisionConfig
from homedeck_vision.describe import SHARED_MODEL, Describer, Description
from homedeck_vision.paths import PartOfflineError, UnsafePathError, resolve_media_file

log = get_logger(__name__)

GPU_HOLDER = "vision"
#: Said in the `error` column of a done row whose picture was not described (Q72 item 2).
VISION_OFF = "vision is switched off on this machine (light mode)"
NO_DESCRIPTION = "no description: this machine has no local model for a private chat"
#: The same, when the day's token limit of the paid picture model is reached and nothing local
#: can stand in (Q73 item 9); the picture is not retried.
SPENDING_LIMIT_DESCRIPTION = "no description: the daily token limit of the picture model is reached"
#: An OCR failure on this delivery or later is final.
OCR_ATTEMPTS = 3


def _skip_reason(job: MediaJob) -> str | None:
    """Stickers, GIFs and video never arrive (the indexer does not publish them); skipped
    defensively by mime all the same (F-VI-5)."""
    mime = (job.mime or "").lower()
    if mime == "image/gif":
        return "a GIF"
    if mime.startswith("video/"):
        return "a video"
    if mime == "image/webp" and job.media_type is MediaType.PHOTO:
        return "a sticker"
    return None


class PartWaiting(Exception):  # noqa: N818 - not an error: the job waits, and is acknowledged
    """The file is in a storage part that is not online. The row says so; the job ends here."""

    def __init__(self, number: int) -> None:
        super().__init__(f"part {number} is not attached")
        self.number = number


class Pipeline:
    def __init__(
        self,
        *,
        pool: "asyncpg.Pool[Any]",
        bus: Bus,
        describer: Describer,
        config: VisionConfig,
        storage: Callable[[], Storage],
        stop: asyncio.Event,
    ) -> None:
        self._pool = pool
        self._bus = bus
        self._describer = describer
        self._config = config
        self._storage = storage
        self._stop = stop

    # --- entry ---

    async def run(self, job: MediaJob, attempt: int) -> None:
        async with process(
            "vision.job",
            chat_id=job.chat_id,
            msg_id=job.msg_id,
            sha256=job.sha256,
            attempt=attempt,
        ):
            try:
                await self._dispatch(job, attempt)
            except PartWaiting as waiting:
                note("waiting", PART_OFFLINE_REASON)
                note("part", waiting.number)
                skipped()

    async def _dispatch(self, job: MediaJob, attempt: int) -> None:
        reason = None if self._config.enabled else VISION_OFF
        reason = reason or _skip_reason(job)
        if reason is not None:
            await store.mark(self._pool, job, "skipped", reason)
            note("reason", reason)
            skipped()
            return
        if job.media_type is MediaType.PHOTO:
            await self._photo(job, attempt)
        elif job.media_type is MediaType.DOCUMENT:
            await self._document(job)
        else:
            await store.mark(self._pool, job, "skipped", "not a picture or a document")
            note("reason", "not a picture or a document")
            skipped()

    # --- helpers ---

    @staticmethod
    def _ref(job: MediaJob) -> MediaRef:
        return MediaRef(
            chat_id=job.chat_id,
            msg_id=job.msg_id,
            date=job.date,
            sha256=job.sha256,
            media_type=job.media_type,
        )

    async def _emit(self, job: MediaJob, done: BaseModel) -> None:
        subject = enrich_subject(done)
        envelope = Envelope[Any].with_id(
            message_event_id(subject, job.chat_id, job.msg_id, 0), subject, self._bus.source, done
        )
        try:
            await self._bus.publish(subject, envelope)
        except BusError as error:
            raise HandlerRetry(str(error)) from error

    async def _fail(self, job: MediaJob, stage: str, reason: str) -> HandlerFatal:
        """Records a final failure: the row, the event, and the exception for the consumer."""
        try:
            await store.mark(self._pool, job, "failed", reason)
            await self._emit(
                job, FailedDone(stage=stage, media=self._ref(job), url_hash=None, error=reason)
            )
        except (HandlerRetry, asyncpg.PostgresError, OSError) as error:
            log.warning("could not record a failure", error_type=type(error).__name__)
        log.error(
            "vision job failed",
            chat_id=job.chat_id,
            msg_id=job.msg_id,
            sha256=job.sha256,
            reason=reason,
        )
        return HandlerFatal(reason)

    async def _registry(self) -> Storage:
        """The registry as it is now. One that cannot be read is no reason to fail a file:
        the job is tried again."""
        try:
            return await asyncio.to_thread(self._storage)
        except StorageError as error:
            raise HandlerRetry("the storage registry cannot be read") from error

    async def _file(self, job: MediaJob, limit: int, stage: str) -> Path:
        storage = await self._registry()
        try:
            path = await asyncio.to_thread(resolve_media_file, storage, job.file_path)
            size = (await asyncio.to_thread(path.stat)).st_size
        except PartOfflineError as error:
            try:
                await store.wait_for_part(self._pool, job)
            except (asyncpg.PostgresError, OSError) as failure:
                raise HandlerRetry(f"database: {type(failure).__name__}") from failure
            raise PartWaiting(error.number) from error
        except UnsafePathError as error:
            raise await self._fail(job, stage, f"the file is not usable: {error}") from error
        except OSError as error:
            raise await self._fail(job, stage, "the file cannot be read") from error
        if size > limit:
            raise await self._fail(job, stage, "the file is too large")
        return path

    # --- photos ---

    def _needs_description(self, text: str, candidate: bool) -> bool:
        """Level 3 (spec §6.3): a photo with no OCR text worth the name, or a candidate."""
        return candidate or len(text.strip()) < self._config.short_ocr_chars

    async def _photo(self, job: MediaJob, attempt: int) -> None:
        existing = await store.blob(self._pool, job.sha256)
        if (
            existing is not None
            and existing.kind != "document"
            and (
                existing.description is not None
                or not self._needs_description(existing.text or "", job.candidate)
            )
        ):
            await self._finish_photo(
                job, existing.text or "", existing.description, existing.model or "", fresh=False
            )
            return

        path = await self._file(job, self._config.max_image_bytes, "ocr")
        if existing is not None and existing.kind in ("ocr", "vision"):
            text = existing.text or ""
        else:
            text = await self._ocr(job, path, attempt)
        description: Description | None = None
        missing: str | None = None
        if self._needs_description(text, job.candidate):
            try:
                description = await self._describe(job, path)
            except LocalModelUnavailableError:
                missing = NO_DESCRIPTION
                note("llm_skipped", "no_local_model")
            except SpendingRefusedError:
                missing = SPENDING_LIMIT_DESCRIPTION
                note("llm_skipped", "spending_limit")
        await self._finish_photo(
            job,
            text,
            description.text if description else None,
            description.model if description else f"tesseract:{self._config.ocr_languages}",
            fresh=True,
            missing=missing,
        )

    async def _ocr(self, job: MediaJob, path: Path, attempt: int) -> str:
        try:
            async with process("vision.ocr", level="debug"):
                result = await asyncio.to_thread(ocr.recognize, path, self._config)
            note("ocr_chars", len(result.text))
        except ocr.UnreadableImageError as error:
            raise await self._fail(job, "ocr", f"not a readable picture: {error}") from error
        except TesseractNotFoundError as error:
            raise HandlerRetry("the tesseract binary is not available") from error
        except (TesseractError, RuntimeError) as error:
            if attempt >= OCR_ATTEMPTS:
                raise await self._fail(
                    job, "ocr", f"Tesseract failed: {type(error).__name__}"
                ) from error
            raise HandlerRetry(f"Tesseract failed: {type(error).__name__}") from error
        return result.text

    async def _describe(self, job: MediaJob, path: Path) -> Description | None:
        """The picture model's description of the photo, or of its whole album, under the
        GPU lock (Ollama runs on the card)."""
        async with process("vision.describe", level="debug", album=job.grouped_id is not None):
            return await self._describe_under_lock(job, path)

    async def _describe_under_lock(self, job: MediaJob, path: Path) -> Description | None:
        album: list[store.AlbumMember] = []
        if job.grouped_id is not None:
            if await sleep_or_stop(self._stop, self._config.album_wait_seconds):
                raise HandlerRetry("stopping")
            album = await store.album(self._pool, job.chat_id, job.grouped_id)
        try:
            async with await gpu_lock.acquire(self._bus, GPU_HOLDER, self._stop):
                shared = await store.description_of(self._pool, job.chat_id, job.msg_id)
                if shared is not None:
                    return Description(shared, SHARED_MODEL)
                members = await self._album_images(job, path, album)
                described = await self._describer.describe(
                    job.chat_id, [url for _msg_id, url in members]
                )
        except (LocalModelUnavailableError, SpendingRefusedError):
            raise
        except (BusError, PrivacyError) as error:
            raise HandlerRetry(f"the picture model could not be used: {error}") from error
        except LlmError as error:
            raise HandlerRetry(str(error)) from error
        except ocr.UnreadableImageError as error:
            raise await self._fail(job, "vision", f"not a readable picture: {error}") from error
        if described is not None and len(members) > 1:
            await store.share_description(
                self._pool,
                job.chat_id,
                [msg_id for msg_id, _url in members],
                described.text,
                described.model,
            )
        return described

    async def _album_images(
        self, job: MediaJob, path: Path, album: list[store.AlbumMember]
    ) -> list[tuple[int, str]]:
        """The photo itself, plus the other members of its album that have no description yet,
        at most `album_max_images` of them."""
        own = (job.msg_id, await asyncio.to_thread(ocr.data_url, path))
        images = [own]
        storage = await self._registry()
        for member in album:
            if len(images) >= self._config.album_max_images:
                break
            if member.msg_id == job.msg_id or member.description is not None:
                continue
            try:
                member_path = await asyncio.to_thread(resolve_media_file, storage, member.file_path)
                images.append((member.msg_id, await asyncio.to_thread(ocr.data_url, member_path)))
            except (PartOfflineError, UnsafePathError, ocr.UnreadableImageError, OSError):
                continue
        images.sort(key=lambda image: image[0])
        return images

    async def _finish_photo(
        self,
        job: MediaJob,
        text: str,
        description: str | None,
        model: str,
        *,
        fresh: bool,
        missing: str | None = None,
    ) -> None:
        kind = "vision" if description else "ocr"
        try:
            await store.finish(
                self._pool,
                job,
                kind=kind,
                text=text or None,
                description=description,
                pages=None,
                model=model,
                save_blob=fresh,
                note=missing,
            )
        except (asyncpg.PostgresError, OSError) as error:
            raise HandlerRetry(f"database: {type(error).__name__}") from error
        ref = self._ref(job)
        if text or not description:
            await self._emit(job, OcrDone(media=ref, model=model, chars=len(text)))
        if description:
            await self._emit(job, VisionDone(media=ref, model=model, chars=len(description)))
        note("kind", kind)
        note("chars", len(text))
        note("described", description is not None)
        note("reused", not fresh)

    # --- documents ---

    async def _document(self, job: MediaJob) -> None:
        existing = await store.blob(self._pool, job.sha256)
        if existing is not None and existing.kind == "document":
            await self._finish_document(
                job,
                existing.text or "",
                existing.pages or 0,
                existing.model or "document",
                fresh=False,
            )
            return
        path = await self._file(job, self._config.max_document_bytes, "document")
        try:
            async with process("vision.document", level="debug"):
                result = await asyncio.to_thread(documents.extract, path, self._config)
        except documents.UnsupportedDocumentError as error:
            await store.mark(self._pool, job, "skipped", str(error))
            note("kind", "document")
            note("reason", str(error))
            skipped()
            return
        except documents.UnreadableDocumentError as error:
            raise await self._fail(job, "document", f"unreadable document: {error}") from error
        await self._finish_document(job, result.text, result.pages, result.model, fresh=True)

    async def _finish_document(
        self, job: MediaJob, text: str, pages: int, model: str, *, fresh: bool
    ) -> None:
        try:
            await store.finish(
                self._pool,
                job,
                kind="document",
                text=text,
                description=None,
                pages=pages,
                model=model,
                save_blob=fresh,
            )
        except (asyncpg.PostgresError, OSError) as error:
            raise HandlerRetry(f"database: {type(error).__name__}") from error
        await self._emit(
            job, DocumentDone(media=self._ref(job), model=model, pages=pages, chars=len(text))
        )
        note("kind", "document")
        note("pages", pages)
        note("chars", len(text))
        note("reused", not fresh)


MEDIA_FILTERS = (subjects.MEDIA_PHOTO, subjects.MEDIA_DOCUMENT)
