"""Shared helpers of the ChatImport fixture generator: source loading, frozen time,
fixture-set writer, folder snapshots, and small builders over ChatImport's own record types.

Nothing in here re-implements ChatImport behaviour; it only arranges inputs and stores
whatever ChatImport's functions return.
"""

from __future__ import annotations

import io
import json
import logging
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from contextlib import contextmanager
from datetime import UTC, datetime
from pathlib import Path
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from collections.abc import Iterator

SOURCE_REV = "e2463be"
SOURCE_SUBPATH = "NEW/chatradar-main"
SCHEMA = 1
GENERATOR = "tests/golden/chatimport/generate_reference.py"

NOW = datetime(2026, 12, 1, 4, 0, 13, tzinfo=UTC)
NOW_TEXT = "2026-12-01T04:00:13Z"

CHAT_ID = -1001000000001
CHAT_TITLE = "Example Group"
CHAT_USERNAME = "example_group"

SOURCE: Path | None = None

RU_HELLO = "\u041f\u0440\u0438\u0432\u0435\u0442, \u043c\u0438\u0440! \u0401\u0436\u0438\u043a \u0439\u043e\u0434"
ES_TEXT = "\u00bfQu\u00e9 tal? Ma\u00f1ana \u00e1\u00e9\u00ed\u00f3\u00fa\u00fc \u00d1\u00c1"
RTL_TEXT = "\u05e9\u05dc\u05d5\u05dd \u200f\u0645\u0631\u062d\u0628\u0627 \u202eabc\u202c"
EMOJI_TEXT = "ok \U0001f600 \U0001f468\u200d\U0001f469\u200d\U0001f467 \U0001f1ea\U0001f1f8 \U0001d11e"


def repo_root() -> Path:
    return Path(__file__).resolve().parents[3]


@contextmanager
def source_folder(explicit: Path | None) -> Iterator[Path]:
    """The `chatradar-main` folder: the given one, or `SOURCE_REV` from git history
    extracted into a temporary directory outside the repository."""
    if explicit is not None:
        yield explicit.resolve()
        return
    archive = subprocess.run(  # noqa: S603
        [
            "git",
            "-C",
            str(repo_root()),
            "archive",
            "--format=tar",
            SOURCE_REV,
            f"{SOURCE_SUBPATH}/src",
            f"{SOURCE_SUBPATH}/pyproject.toml",
        ],
        check=True,
        capture_output=True,
    ).stdout
    with tempfile.TemporaryDirectory(prefix="homedeck-chatimport-src-") as tmp:
        with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
            tar.extractall(tmp, filter="data")
        yield Path(tmp) / SOURCE_SUBPATH


def attach_source(folder: Path) -> str:
    """Make `chatimport` importable from `folder/src`; returns its declared version."""
    global SOURCE
    SOURCE = folder
    src = folder / "src"
    if not (src / "chatimport" / "records.py").is_file():
        raise SystemExit(f"{folder} does not look like a chatradar-main folder (no src/chatimport)")
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(src))
    logging.disable(logging.CRITICAL)
    pyproject = tomllib.loads((folder / "pyproject.toml").read_text(encoding="utf-8"))
    return str(pyproject["project"]["version"])


class FixedClock:
    def now(self) -> datetime:
        return NOW

    async def sleep(self, seconds: float) -> None:
        return None


def json_bytes(value: object, *, indent: int | None = 2) -> bytes:
    return (json.dumps(value, ensure_ascii=True, indent=indent) + "\n").encode("ascii")


def compact(value: object) -> str:
    return json.dumps(value, ensure_ascii=True, separators=(", ", ": "))


@contextmanager
def scratch() -> Iterator[Path]:
    with tempfile.TemporaryDirectory(prefix="homedeck-chatimport-work-") as tmp:
        yield Path(tmp)


def snapshot(folder: Path) -> dict[str, bytes]:
    """Every file under `folder` (relative POSIX path -> exact bytes); empty folders vanish."""
    files: dict[str, bytes] = {}
    if folder.is_dir():
        for path in folder.rglob("*"):
            if path.is_file():
                files[path.relative_to(folder).as_posix()] = path.read_bytes()
    return dict(sorted(files.items()))


def write_tree(folder: Path, files: dict[str, bytes]) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        target = folder / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)


def load_tree(folder: Path, files: dict[str, bytes]) -> Path:
    if folder.exists():
        shutil.rmtree(folder)
    write_tree(folder, files)
    return folder


class FixtureSet:
    """One directory of the fixture tree plus its `index.json`."""

    def __init__(self, out: Path, name: str, description: str, version: str) -> None:
        self.name = name
        self.dir = out / name
        self.description = description
        self.version = version
        self.cases: list[dict[str, Any]] = []
        self.extra: dict[str, Any] = {}
        if self.dir.exists():
            shutil.rmtree(self.dir)
        self.dir.mkdir(parents=True)

    def file(self, rel: str, data: bytes) -> str:
        path = self.dir / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return rel

    def tree(self, rel: str, files: dict[str, bytes]) -> str:
        if not files:
            raise ValueError(f"{self.name}/{rel}: an empty folder cannot be stored in git")
        write_tree(self.dir / rel, files)
        return rel

    def case(self, case_id: str, operation: str, **fields: Any) -> None:
        if any(existing["id"] == case_id for existing in self.cases):
            raise ValueError(f"duplicate case id {self.name}/{case_id}")
        self.cases.append({"id": case_id, "operation": operation, **fields})

    def finish(self) -> int:
        header: dict[str, Any] = {
            "schema": SCHEMA,
            "set": self.name,
            "description": self.description,
            "generator": GENERATOR,
            "chatimport_version": self.version,
            **self.extra,
        }
        lines = [
            "{",
            *(f"  {json.dumps(key)}: {json.dumps(value, ensure_ascii=True)}," for key, value in header.items()),
            '  "cases": [',
        ]
        lines.extend(
            f"    {compact(case)}{',' if position < len(self.cases) - 1 else ''}"
            for position, case in enumerate(self.cases)
        )
        lines.extend(["  ]", "}"])
        (self.dir / "index.json").write_bytes(("\n".join(lines) + "\n").encode("ascii"))
        return len(self.cases)


def message(msg_id: int, date: str, text: str | None = None, **fields: Any) -> Any:
    from chatimport.records import MessageRecord, parse_dt

    fields.setdefault("chat_id", CHAT_ID)
    fields.setdefault("sender_id", 1000000 + msg_id % 7)
    fields.setdefault("sender_name", "Test User")
    fields.setdefault("sender_username", "test_user")
    fields.setdefault("link", f"https://t.me/{CHAT_USERNAME}/{msg_id}")
    fetched = fields.pop("fetched_at", date)
    return MessageRecord(
        msg_id=msg_id,
        date=parse_dt(date),
        fetched_at=parse_dt(fetched),
        text=f"Message {msg_id}" if text is None else text,
        **fields,
    )


def edit(msg_id: int, edit_date: str, text: str, detected_by: str = "event", **fields: Any) -> Any:
    from chatimport.records import EditRecord, parse_dt

    fetched = fields.pop("fetched_at", edit_date)
    return EditRecord(
        chat_id=fields.pop("chat_id", CHAT_ID),
        msg_id=msg_id,
        edit_date=parse_dt(edit_date),
        fetched_at=parse_dt(fetched),
        text=text,
        detected_by=detected_by,
        **fields,
    )


def delete(msg_ids: tuple[int, ...], fetched_at: str, detected_by: str = "event") -> Any:
    from chatimport.records import DeleteRecord, parse_dt

    return DeleteRecord(
        chat_id=CHAT_ID, msg_ids=msg_ids, fetched_at=parse_dt(fetched_at), detected_by=detected_by
    )


def media_saved(msg_id: int, file: str, fetched_at: str) -> Any:
    from chatimport.records import MediaSavedRecord, parse_dt

    return MediaSavedRecord(
        chat_id=CHAT_ID, msg_id=msg_id, file=file, fetched_at=parse_dt(fetched_at)
    )


def lines_of(records: list[Any]) -> bytes:
    from chatimport.records import record_to_bytes

    return b"".join(record_to_bytes(record) for record in records)


def fresh_state(chat_id: int = CHAT_ID, title: str = CHAT_TITLE) -> Any:
    from chatimport.storage.state import new_state

    return new_state(chat_id, title, CHAT_USERNAME, NOW)


def build_chat_folder(
    folder: Path,
    steps: list[tuple[str, str | None, list[Any]]],
    max_chunk_bytes: int = 10**9,
    chat_id: int = CHAT_ID,
    title: str = CHAT_TITLE,
) -> Any:
    """A chat folder made by ChatImport's own writer: steps are `(operation, month, records)`."""
    from chatimport.storage.writer import ChunkWriter

    writer = ChunkWriter(folder, max_chunk_bytes, FixedClock().now)
    state = fresh_state(chat_id, title)
    for operation, month, records in steps:
        if operation == "append":
            state = writer.append(state, records)
        elif operation == "write_month":
            state = writer.write_month(state, month or "", records)
        elif operation == "merge_month":
            state = writer.merge_month(state, month or "", records)
        else:
            raise ValueError(operation)
    return state
