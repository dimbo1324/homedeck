# pyright: basic
"""Helpers of the vision tests. The module name is unique on purpose: the workspace's test
folders share one import path, and a generic name would collide."""

from collections.abc import Callable
from dataclasses import dataclass, field
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from homedeck_common.events import MediaJob, MediaType
from homedeck_common.storage import Kind, PartEntry, Registry, Storage
from homedeck_vision import store
from homedeck_vision.config import VisionConfig
from homedeck_vision.describe import Description


def make_config(**overrides: Any) -> VisionConfig:
    values: dict[str, Any] = {
        "ocr_languages": "rus+spa+eng",
        "tesseract_cmd": None,
        "concurrency": 2,
        "min_word_confidence": 45.0,
        "short_ocr_chars": 40,
        "album_wait_seconds": 0.0,
        "album_max_images": 4,
        "max_pages": 30,
        "max_text_chars": 200_000,
        "max_image_bytes": 1_000_000,
        "max_document_bytes": 1_000_000,
    }
    values.update(overrides)
    return VisionConfig(**values)


def make_job(msg_id: int = 1, **overrides: Any) -> MediaJob:
    values: dict[str, Any] = {
        "chat_id": -1001,
        "msg_id": msg_id,
        "date": datetime(2026, 12, 1, 10, 0, tzinfo=UTC),
        "media_type": MediaType.PHOTO,
        "file_path": f"chat/media/{msg_id}.jpg",
        "sha256": f"{msg_id:064x}",
        "mime": "image/jpeg",
        "size": 10,
        "duration_s": None,
        "grouped_id": None,
        "lang_hint": None,
        "candidate": False,
    }
    values.update(overrides)
    return MediaJob(**values)


def fixed_storage(archive: Path) -> Callable[[], Storage]:
    """One part, whose archive is `archive`: what a system that never switched has."""

    def load() -> Storage:
        folders: dict[Kind, Path] = {"archive": archive, "backups": archive, "exports": archive}
        return Storage(Registry.single(), folders, archive.parent / "parts")

    return load


def two_parts(root: Path, *, attached: bool = True, present: bool = True) -> Storage:
    """Part 1 under `root/data`, part 2 under `root/parts/2`; `present` is whether its disk is
    there (its `part.json`), `attached` whether the registry says so."""
    started = datetime(2026, 12, 1, tzinfo=UTC)
    registry = Registry(
        installation="inst",
        active={"archive": 1, "backups": 1, "exports": 1},
        parts=(
            PartEntry(1, "", started, True),
            PartEntry(2, "E:/part-2", started, attached),
        ),
    )
    data = root / "data"
    (data / "archive" / "chat" / "media").mkdir(parents=True, exist_ok=True)
    second = root / "parts" / "2"
    (second / "archive" / "chat" / "media").mkdir(parents=True, exist_ok=True)
    if present:
        (second / "part.json").write_text("{}", encoding="utf-8")
    folders: dict[Kind, Path] = {
        "archive": data / "archive",
        "backups": data / "backups",
        "exports": data / "exports",
    }
    return Storage(registry, folders, root / "parts", data / "config")


def write_media(archive: Path, msg_id: int, content: bytes = b"bytes", suffix: str = "jpg") -> str:
    relative = f"chat/media/{msg_id}.{suffix}"
    (archive / relative).write_bytes(content)
    return relative


@dataclass
class FakeBus:
    source: str = "vision"
    published: list[tuple[str, Any]] = field(default_factory=list)
    fail_with: Exception | None = None

    async def publish(self, subject: str, envelope: Any) -> None:
        if self.fail_with is not None:
            raise self.fail_with
        self.published.append((subject, envelope))

    def subjects(self) -> list[str]:
        return [subject for subject, _ in self.published]

    def payloads(self) -> list[Any]:
        return [envelope.payload for _, envelope in self.published]


@dataclass
class FakeStore:
    """The in-memory twin of `homedeck_vision.store`, patched in place."""

    blobs: dict[str, store.Blob] = field(default_factory=dict)
    rows: dict[tuple[int, int], dict[str, Any]] = field(default_factory=dict)
    marks: list[tuple[int, str, str]] = field(default_factory=list)
    finishes: list[dict[str, Any]] = field(default_factory=list)
    album_members: list[store.AlbumMember] = field(default_factory=list)
    shared: list[tuple[list[int], str, str]] = field(default_factory=list)
    descriptions: dict[int, str] = field(default_factory=dict)
    waits: list[int] = field(default_factory=list)
    waiting: list[MediaJob] = field(default_factory=list)
    asked_offline: list[int] = field(default_factory=list)

    async def wait_for_part(self, _pool: Any, job: MediaJob) -> None:
        self.waits.append(job.msg_id)
        self.rows[(job.chat_id, job.msg_id)] = {"status": "deferred", "error": "part_offline"}

    async def waiting_for_part(self, _pool: Any, _limit: int, offline: list[int]) -> list[MediaJob]:
        self.asked_offline = offline
        return list(self.waiting)

    async def blob(self, _pool: Any, sha256: str) -> store.Blob | None:
        return self.blobs.get(sha256)

    async def finish(self, _pool: Any, job: MediaJob, **fields: Any) -> None:
        self.finishes.append({"msg_id": job.msg_id, **fields})
        if fields["save_blob"]:
            self.blobs[job.sha256] = store.Blob(
                fields["kind"],
                fields["text"],
                fields["description"],
                fields["pages"],
                fields["model"],
            )
        self.rows[(job.chat_id, job.msg_id)] = {"status": "done", **fields}

    async def mark(self, _pool: Any, job: MediaJob, status: str, reason: str) -> None:
        self.marks.append((job.msg_id, status, reason))
        self.rows[(job.chat_id, job.msg_id)] = {"status": status, "error": reason}

    async def description_of(self, _pool: Any, _chat_id: int, msg_id: int) -> str | None:
        return self.descriptions.get(msg_id)

    async def album(self, _pool: Any, _chat_id: int, _grouped_id: int) -> list[store.AlbumMember]:
        return list(self.album_members)

    async def share_description(
        self, _pool: Any, _chat_id: int, msg_ids: list[int], description: str, model: str
    ) -> None:
        self.shared.append((msg_ids, description, model))
        for msg_id in msg_ids:
            self.descriptions.setdefault(msg_id, description)


class FakeGuard:
    def __init__(self, journal: list[str]) -> None:
        self._journal = journal

    async def __aenter__(self) -> "FakeGuard":
        self._journal.append("lock")
        return self

    async def __aexit__(self, *_exc: object) -> None:
        self._journal.append("unlock")


class FakeDescriber:
    def __init__(self, journal: list[str], answer: Description | None = None) -> None:
        self.journal = journal
        self.answer = answer if answer is not None else Description("a cat on a sofa", "gemma-3-4b")
        self.calls: list[tuple[int, list[str]]] = []
        self.error: Exception | None = None

    async def describe(self, chat_id: int, images: list[str]) -> Description | None:
        self.journal.append("describe")
        self.calls.append((chat_id, images))
        if self.error is not None:
            raise self.error
        return self.answer
