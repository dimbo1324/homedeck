"""Part keys, media paths and the registry: the same cases as `server_common::storage`."""

import json
from datetime import UTC, datetime
from pathlib import Path

import pytest

from homedeck_common.settings import DataPaths
from homedeck_common.storage import (
    PART_OFFLINE_REASON,
    KeyFormatError,
    PartEntry,
    PartOfflineError,
    Registry,
    Storage,
    StorageError,
    UnknownPartError,
    UnsafePathError,
    media_path,
    parse_media_path,
    parse_part_key,
    parse_registry,
    part_key,
    read_registry,
)

pytest.importorskip("hypothesis")
from hypothesis import given
from hypothesis import strategies as st

CASES = json.loads(
    (Path(__file__).parents[3] / "contracts" / "storage" / "keys.json").read_text("utf-8")
)
STAMP = datetime(2027, 3, 2, 14, 20, 41, tzinfo=UTC)


def test_the_shared_part_key_cases_hold() -> None:
    for case in CASES["part_keys"]["valid"]:
        assert part_key(case["part"], case["key"]) == case["text"]
        assert parse_part_key(case["text"]) == (case["part"], case["key"])
    for text in CASES["part_keys"]["invalid"]:
        with pytest.raises(KeyFormatError):
            parse_part_key(text)


def test_the_shared_media_path_cases_hold() -> None:
    for case in CASES["media_paths"]["valid"]:
        assert media_path(case["part"], case["path"]) == case["text"]
        assert parse_media_path(case["text"]) == (case["part"], case["path"])
    for text in CASES["media_paths"]["invalid"]:
        with pytest.raises(KeyFormatError):
            parse_media_path(text)


@given(
    st.integers(1, 99),
    st.from_regex(r"[0-9]{4}-(0[1-9]|1[0-2])_[0-9]{3}(\.jsonl)?", fullmatch=True),
)
def test_a_part_key_survives_the_round_trip(part: int, key: str) -> None:
    assert parse_part_key(part_key(part, key)) == (part, key)


@given(
    st.integers(1, 99),
    st.from_regex(r"[a-z]{1,8}_-?[0-9]{1,12}/media/[a-z0-9_.-]{1,12}", fullmatch=True),
)
def test_a_media_path_survives_the_round_trip(part: int, relative: str) -> None:
    assert parse_media_path(media_path(part, relative)) == (part, relative)


@given(st.text(max_size=24))
def test_whatever_parses_is_written_back_the_same_way(text: str) -> None:
    try:
        part, key = parse_part_key(text)
    except KeyFormatError:
        pass
    else:
        assert part_key(part, key) == text
    try:
        part, path = parse_media_path(text)
    except KeyFormatError:
        return
    assert media_path(part, path) == text


SAMPLE = """
installation = "01JFX9ABCDEF"

[active]
archive = 2
backups = 2
exports = 1

[[part]]
number = 1
host_path = "C:/homedeck/data"
opened_at = "2026-12-21T06:11:07Z"
attached = true

[[part]]
number = 2
host_path = "E:/homedeck-part-2"
opened_at = "2027-03-02T14:20:41Z"
attached = true
"""


def test_the_registry_of_the_design_is_read_and_written_back() -> None:
    registry = parse_registry(SAMPLE)
    assert registry.active == {"archive": 2, "backups": 2, "exports": 1}
    assert [entry.number for entry in registry.parts] == [1, 2]
    assert parse_registry(registry.to_toml()) == registry


def test_a_registry_that_breaks_a_rule_is_refused() -> None:
    for broken in (
        SAMPLE.replace("number = 2", "number = 100"),
        SAMPLE.replace("number = 2", "number = 1"),
        SAMPLE.replace("archive = 2", "archive = 7"),
        SAMPLE.replace('"E:/homedeck-part-2"', '""'),
        SAMPLE.replace('installation = "01JFX9ABCDEF"', 'installation = "a b"'),
        SAMPLE.replace(
            "attached = true\n\n[[part]]\nnumber = 2", "attached = false\n\n[[part]]\nnumber = 2"
        ).replace("archive = 2", "archive = 1"),
        "not = [valid",
    ):
        with pytest.raises(StorageError):
            parse_registry(broken)


def test_a_missing_registry_is_one_part_and_a_broken_one_is_an_error(tmp_path: Path) -> None:
    assert read_registry(tmp_path / "storage.toml") is None
    (tmp_path / "storage.toml").write_text("= nope", encoding="utf-8")
    with pytest.raises(StorageError):
        read_registry(tmp_path / "storage.toml")


def _paths(root: Path) -> DataPaths:
    for folder in ("archive", "backups", "exports", "config"):
        (root / "data" / folder).mkdir(parents=True, exist_ok=True)
    data = root / "data"
    return DataPaths(
        archive=data / "archive",
        config=data / "config",
        exports=data / "exports",
        backups=data / "backups",
        models=data / "models",
        session=data / "session",
    )


def _two_parts(root: Path, *, online: bool = True) -> Storage:
    paths = _paths(root)
    registry = Registry(
        "inst-01",
        {"archive": 1, "backups": 1, "exports": 1},
        (
            PartEntry(1, "C:/homedeck/data", STAMP, True),
            PartEntry(2, "E:/homedeck-part-2", STAMP, True),
        ),
    )
    registry.write(paths.config / "storage.toml")
    if online:
        (root / "parts" / "2" / "archive").mkdir(parents=True)
        (root / "parts" / "2" / "part.json").write_text("{}", encoding="utf-8")
    return Storage.load(paths, {"HOMEDECK_PARTS_DIR": str(root / "parts")})


def test_a_missing_registry_loads_as_part_one_active_for_everything(tmp_path: Path) -> None:
    storage = Storage.load(_paths(tmp_path), {"HOMEDECK_PARTS_DIR": str(tmp_path / "parts")})
    assert storage.online_parts() == [1]
    assert storage.active_folder("archive") == tmp_path / "data" / "archive"
    assert storage.folder(2, "archive") is None


def test_a_part_is_online_when_attached_and_its_part_file_is_there(tmp_path: Path) -> None:
    assert _two_parts(tmp_path / "a").online_parts() == [1, 2]
    assert _two_parts(tmp_path / "b", online=False).online_parts() == [1]


def test_part_one_is_offline_without_its_archive(tmp_path: Path) -> None:
    storage = _two_parts(tmp_path)
    (tmp_path / "data" / "archive").rmdir()
    assert (tmp_path / "data" / "config").is_dir()
    assert not storage.is_online(1)


def test_the_active_part_and_sealing_follow_the_registry(tmp_path: Path) -> None:
    storage = _two_parts(tmp_path)
    moved = Storage(
        storage.registry.with_active("archive", 2), storage.part_one, storage.parts_root
    )
    assert moved.active_folder("archive") == tmp_path / "parts" / "2" / "archive"
    assert moved.is_sealed(1, "archive")
    assert not moved.is_sealed(1, "backups")
    with pytest.raises(UnknownPartError):
        storage.registry.with_active("archive", 9)


def test_media_resolves_in_its_own_part_and_waits_when_the_part_is_away(tmp_path: Path) -> None:
    storage = _two_parts(tmp_path)
    for archive in (tmp_path / "data" / "archive", tmp_path / "parts" / "2" / "archive"):
        (archive / "chat_1" / "media").mkdir(parents=True)
        (archive / "chat_1" / "media" / "5.ogg").write_bytes(b"x")
    assert storage.resolve_media("chat_1/media/5.ogg").is_file()
    assert "parts" in storage.resolve_media("p2/chat_1/media/5.ogg").parts
    (tmp_path / "parts" / "2" / "part.json").unlink()
    with pytest.raises(PartOfflineError):
        storage.resolve_media("p2/chat_1/media/5.ogg")
    with pytest.raises(UnknownPartError):
        storage.resolve_media("p3/chat_1/media/5.ogg")
    with pytest.raises(KeyFormatError):
        storage.resolve_media("p1/chat_1/media/5.ogg")


def test_hostile_media_paths_are_refused_in_every_part(tmp_path: Path) -> None:
    storage = _two_parts(tmp_path)
    (tmp_path / "secret").write_text("s", encoding="utf-8")
    for prefix in ("", "p2/"):
        for path in (
            "../secret",
            "chat_1/../../secret",
            "/etc/passwd",
            "chat_1\\x",
            "chat_1/./x",
            "chat_1//x",
            "nope/x",
        ):
            with pytest.raises(StorageError):
                storage.resolve_media(prefix + path)
    with pytest.raises(UnsafePathError):
        storage.resolve_media("p2/../secret")


def test_part_one_keeps_its_file_beside_the_registry(tmp_path: Path) -> None:
    storage = Storage(
        Registry.single(),
        {
            "archive": tmp_path / "data" / "archive",
            "backups": tmp_path / "b",
            "exports": tmp_path / "e",
        },
        tmp_path / "parts",
        tmp_path / "data" / "config",
    )
    assert storage.meta_path(1) == tmp_path / "data" / "config" / "part-1.json"
    assert storage.meta_path(2) == tmp_path / "parts" / "2" / "part.json"


def test_the_waiting_reason_is_the_one_the_rust_services_write() -> None:
    assert PART_OFFLINE_REASON == "part_offline"
