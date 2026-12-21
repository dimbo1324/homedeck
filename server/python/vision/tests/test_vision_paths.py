# pyright: basic
import os
from pathlib import Path

import pytest
from vision_support import fixed_storage, two_parts

from homedeck_vision.paths import PartOfflineError, UnsafePathError, resolve_media_file


@pytest.fixture
def root(tmp_path: Path) -> Path:
    (tmp_path / "chat" / "media").mkdir(parents=True)
    (tmp_path / "chat" / "media" / "5.jpg").write_bytes(b"x")
    (tmp_path / "secret.txt").write_text("outside")
    return tmp_path


def test_a_plain_relative_path_resolves_to_the_file(root: Path) -> None:
    found = resolve_media_file(fixed_storage(root)(), "chat/media/5.jpg")
    assert found == (root / "chat/media/5.jpg").resolve()


@pytest.mark.parametrize(
    "relative",
    [
        "",
        "/etc/passwd",
        "../secret.txt",
        "chat/../../secret.txt",
        "chat/media/../../../secret.txt",
        "chat\\media\\5.jpg",
        "chat/media/5.jpg\x00.txt",
        "chat//media/5.jpg",
        "./chat/media/5.jpg",
        "chat/./media/5.jpg",
        "chat/media",
        "chat/media/missing.jpg",
        "C:/Windows/win.ini",
    ],
)
def test_paths_that_could_leave_the_archive_or_are_not_files_are_refused(
    root: Path, relative: str
) -> None:
    with pytest.raises(UnsafePathError):
        resolve_media_file(fixed_storage(root)(), relative)


@pytest.mark.skipif(os.name == "nt", reason="symlinks need privileges on Windows")
def test_a_link_as_the_file_or_on_the_way_is_never_followed(
    root: Path, tmp_path_factory: pytest.TempPathFactory
) -> None:
    outside = tmp_path_factory.mktemp("outside")
    (outside / "stolen.jpg").write_bytes(b"s")
    (root / "chat/media/6.jpg").symlink_to(outside / "stolen.jpg")
    (root / "chat/linked").symlink_to(outside, target_is_directory=True)
    with pytest.raises(UnsafePathError):
        resolve_media_file(fixed_storage(root)(), "chat/media/6.jpg")
    with pytest.raises(UnsafePathError):
        resolve_media_file(fixed_storage(root)(), "chat/linked/stolen.jpg")
    assert resolve_media_file(fixed_storage(root)(), "chat/media/5.jpg").is_file()


def test_a_file_is_found_in_the_part_its_path_names(tmp_path: Path) -> None:
    storage = two_parts(tmp_path)
    (tmp_path / "data/archive/chat/media/1.jpg").write_bytes(b"one")
    (tmp_path / "parts/2/archive/chat/media/2.jpg").write_bytes(b"two")
    assert resolve_media_file(storage, "chat/media/1.jpg").read_bytes() == b"one"
    assert resolve_media_file(storage, "p2/chat/media/2.jpg").read_bytes() == b"two"
    with pytest.raises(UnsafePathError):
        resolve_media_file(storage, "p2/chat/media/1.jpg")


@pytest.mark.parametrize(("attached", "present"), [(False, True), (True, False), (False, False)])
def test_a_file_of_a_part_that_is_not_online_waits_instead_of_being_missing(
    tmp_path: Path, attached: bool, present: bool
) -> None:
    storage = two_parts(tmp_path, attached=attached, present=present)
    (tmp_path / "parts/2/archive/chat/media/2.jpg").write_bytes(b"two")
    with pytest.raises(PartOfflineError) as caught:
        resolve_media_file(storage, "p2/chat/media/2.jpg")
    assert caught.value.number == 2


@pytest.mark.parametrize(
    "stored",
    ["p7/chat/media/2.jpg", "p1/chat/media/1.jpg", "p02/chat/media/2.jpg", "p2", "p2/", "p2/../x"],
)
def test_a_prefix_that_names_no_part_is_a_bad_path_not_a_wait(tmp_path: Path, stored: str) -> None:
    with pytest.raises(UnsafePathError):
        resolve_media_file(two_parts(tmp_path), stored)
