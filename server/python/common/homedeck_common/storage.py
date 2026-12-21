"""Storage in parts (`docs/storage-parts.md`), the mirror of `server_common::storage`: the
registry, the part's folders, part keys (`p2:2026-12_001`) and media paths (`p2/chat_…`)."""

import os
import re
import tomllib
from collections.abc import Mapping
from dataclasses import dataclass, replace
from datetime import UTC, datetime
from pathlib import Path, PurePosixPath
from typing import Literal

from homedeck_common.errors import CommonError
from homedeck_common.settings import DataPaths

REGISTRY_FILE = "storage.toml"
PART_FILE = "part.json"
PART_ONE_FILE = "part-1.json"
FIRST_PART = 1
MAX_PART = 99
PARTS_DIR_VARIABLE = "HOMEDECK_PARTS_DIR"
DEFAULT_PARTS_DIR = "/data/parts"
PART_OFFLINE_REASON = "part_offline"

Kind = Literal["archive", "backups", "exports"]
KINDS: tuple[Kind, ...] = ("archive", "backups", "exports")

_ID = re.compile(r"[A-Za-z0-9_-]{0,64}")
_FORBIDDEN = (":", "/", "\\", "\x00")
_EPOCH = datetime(1970, 1, 1, tzinfo=UTC)


class StorageError(CommonError):
    pass


class KeyFormatError(StorageError):
    pass


class PartOfflineError(StorageError):
    def __init__(self, number: int) -> None:
        super().__init__(f"part {number} is not attached")
        self.number = number


class UnknownPartError(StorageError):
    def __init__(self, number: int) -> None:
        super().__init__(f"part {number} is not in the registry")
        self.number = number


class UnsafePathError(StorageError):
    """Outside the archive, behind a link, missing, or not a plain file."""


def _prefixed_number(digits: str) -> int | None:
    if not digits or len(digits) > 2 or digits.startswith("0"):
        return None
    if not all(c in "0123456789" for c in digits):
        return None
    number = int(digits)
    return number if FIRST_PART < number <= MAX_PART else None


def part_key(part: int, key: str) -> str:
    return key if part <= FIRST_PART else f"p{part}:{key}"


def parse_part_key(text: str) -> tuple[int, str]:
    if text.startswith("p") and len(text) > 1 and text[1] in "0123456789":
        digits, separator, key = text[1:].partition(":")
        number = _prefixed_number(digits)
        if not separator or number is None or not key or any(c in key for c in _FORBIDDEN):
            raise KeyFormatError("not a valid storage reference")
        return number, key
    if not text or any(c in text for c in _FORBIDDEN):
        raise KeyFormatError("not a valid storage reference")
    return FIRST_PART, text


def media_path(part: int, relative: str) -> str:
    return relative if part <= FIRST_PART else f"p{part}/{relative}"


def parse_media_path(text: str) -> tuple[int, str]:
    if not text:
        raise KeyFormatError("not a valid storage reference")
    first = text.split("/", 1)[0]
    digits = first[1:]
    if first.startswith("p") and digits and all(c in "0123456789" for c in digits):
        number = _prefixed_number(digits)
        rest = text[len(first) + 1 :]
        if number is None or not rest:
            raise KeyFormatError("not a valid storage reference")
        return number, rest
    return FIRST_PART, text


def resolve_plain_file(root: Path, relative: str) -> Path:
    """`relative` is data from the bus: plain names, no link on the way (invariant I7)."""
    if not relative or "\\" in relative or "\x00" in relative:
        raise UnsafePathError("not a relative archive path")
    parts = relative.split("/")
    if PurePosixPath(relative).is_absolute() or any(part in ("", ".", "..") for part in parts):
        raise UnsafePathError("not a relative archive path")
    current = root
    for part in parts:
        current = current / part
        if current.is_symlink():
            raise UnsafePathError("a link on the path")
    try:
        resolved = current.resolve(strict=True)
        resolved.relative_to(root.resolve(strict=True))
    except (OSError, ValueError) as error:
        raise UnsafePathError("outside the archive or missing") from error
    if not resolved.is_file():
        raise UnsafePathError("not a plain file")
    return resolved


@dataclass(frozen=True, slots=True)
class PartEntry:
    number: int
    host_path: str
    opened_at: datetime
    attached: bool


@dataclass(frozen=True, slots=True)
class Registry:
    installation: str
    active: Mapping[Kind, int]
    parts: tuple[PartEntry, ...]

    @classmethod
    def single(cls) -> "Registry":
        entry = PartEntry(FIRST_PART, "", _EPOCH, True)
        return cls("", dict.fromkeys(KINDS, FIRST_PART), (entry,))

    def part(self, number: int) -> PartEntry | None:
        return next((entry for entry in self.parts if entry.number == number), None)

    def validate(self) -> None:
        if not _ID.fullmatch(self.installation):
            raise StorageError("installation holds letters, digits, - and _ only, at most 64")
        seen: set[int] = set()
        for entry in self.parts:
            if not FIRST_PART <= entry.number <= MAX_PART:
                raise StorageError(f"part number {entry.number} is out of range")
            if entry.number in seen:
                raise StorageError(f"part {entry.number} is listed twice")
            seen.add(entry.number)
            if len(entry.host_path) > 4096 or any(c < " " or c == "\x7f" for c in entry.host_path):
                raise StorageError(f"part {entry.number} has an unusable host_path")
            if entry.number != FIRST_PART and not entry.host_path:
                raise StorageError(f"part {entry.number} has no host_path")
        if FIRST_PART not in seen:
            raise StorageError("part 1 is missing")
        for kind in KINDS:
            entry = self.part(self.active[kind])
            if entry is None or not entry.attached:
                raise StorageError(f"{kind} is active in a part that is missing or not attached")

    def with_active(self, kind: Kind, number: int) -> "Registry":
        entry = self.part(number)
        if entry is None:
            raise UnknownPartError(number)
        if not entry.attached:
            raise PartOfflineError(number)
        return replace(self, active={**self.active, kind: number})

    def to_toml(self) -> str:
        self.validate()
        lines = [f"installation = {_quote(self.installation)}", "", "[active]"]
        lines += [f"{kind} = {self.active[kind]}" for kind in KINDS]
        for entry in sorted(self.parts, key=lambda item: item.number):
            stamp = entry.opened_at.astimezone(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
            lines += [
                "",
                "[[part]]",
                f"number = {entry.number}",
                f"host_path = {_quote(entry.host_path)}",
                f"opened_at = {_quote(stamp)}",
                f"attached = {'true' if entry.attached else 'false'}",
            ]
        return "\n".join(lines) + "\n"

    def write(self, path: Path) -> None:
        temporary = path.with_name(f".{path.name}.{os.getpid()}.tmp")
        try:
            with temporary.open("w", encoding="utf-8", newline="\n") as handle:
                handle.write(self.to_toml())
                handle.flush()
                os.fsync(handle.fileno())
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


def _quote(text: str) -> str:
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped}"'


def parse_registry(text: str) -> Registry:
    try:
        data = tomllib.loads(text)
        active_raw = data["active"]
        active: dict[Kind, int] = {kind: int(active_raw[kind]) for kind in KINDS}
        parts = tuple(
            PartEntry(
                int(raw["number"]),
                str(raw["host_path"]),
                datetime.fromisoformat(str(raw["opened_at"])),
                bool(raw["attached"]),
            )
            for raw in data.get("part", [])
        )
        registry = Registry(
            str(data["installation"]), active, tuple(sorted(parts, key=lambda p: p.number))
        )
    except (tomllib.TOMLDecodeError, KeyError, TypeError, ValueError) as error:
        raise StorageError(f"the storage registry is not valid: {type(error).__name__}") from error
    registry.validate()
    return registry


def read_registry(path: Path) -> Registry | None:
    try:
        text = path.read_text(encoding="utf-8")
    except FileNotFoundError:
        return None
    except OSError as error:
        raise StorageError(
            f"could not read the storage registry: {type(error).__name__}"
        ) from error
    return parse_registry(text.lstrip("\ufeff"))


@dataclass(frozen=True, slots=True)
class Storage:
    registry: Registry
    part_one: Mapping[Kind, Path]
    parts_root: Path
    config_dir: Path | None = None

    @classmethod
    def load(cls, paths: DataPaths, environ: Mapping[str, str] | None = None) -> "Storage":
        env = os.environ if environ is None else environ
        parts_root = Path(env.get(PARTS_DIR_VARIABLE, "").strip() or DEFAULT_PARTS_DIR)
        registry = read_registry(paths.config / REGISTRY_FILE) or Registry.single()
        part_one: dict[Kind, Path] = {
            "archive": paths.archive,
            "backups": paths.backups,
            "exports": paths.exports,
        }
        return cls(registry, part_one, parts_root, paths.config)

    def root_of(self, number: int) -> Path:
        if number == FIRST_PART:
            return self.part_one["archive"].parent
        return self.parts_root / str(number)

    def meta_path(self, number: int) -> Path:
        """Part 1 has no folder of its own in a container: its file sits beside the registry."""
        if number == FIRST_PART:
            config = self.config_dir or self.part_one["archive"].parent / "config"
            return config / PART_ONE_FILE
        return self.root_of(number) / PART_FILE

    def folder(self, number: int, kind: Kind) -> Path | None:
        if self.registry.part(number) is None:
            return None
        return self.part_one[kind] if number == FIRST_PART else self.root_of(number) / kind

    def active(self, kind: Kind) -> int:
        return self.registry.active[kind]

    def active_folder(self, kind: Kind) -> Path:
        return self.folder(self.active(kind), kind) or self.part_one[kind]

    def is_sealed(self, number: int, kind: Kind) -> bool:
        return self.active(kind) != number

    def is_online(self, number: int) -> bool:
        entry = self.registry.part(number)
        if entry is None or not entry.attached:
            return False
        if number == FIRST_PART:
            # Its parent is `/data`, which every container has: only the archive tells.
            archive = self.folder(FIRST_PART, "archive")
            return archive is not None and archive.is_dir()
        marker = self.meta_path(number)
        return marker.is_file() and not marker.is_symlink()

    def online_parts(self) -> list[int]:
        return [entry.number for entry in self.registry.parts if self.is_online(entry.number)]

    def resolve_media(self, stored: str) -> Path:
        number, relative = parse_media_path(stored)
        folder = self.folder(number, "archive")
        if folder is None:
            raise UnknownPartError(number)
        if not self.is_online(number):
            raise PartOfflineError(number)
        return resolve_plain_file(folder, relative)
