# pyright: basic
import os
from pathlib import Path

import pytest

from homedeck_vision.paths import UnsafePathError, resolve_archive_file


@pytest.fixture
def root(tmp_path: Path) -> Path:
    (tmp_path / "chat" / "media").mkdir(parents=True)
    (tmp_path / "chat" / "media" / "5.jpg").write_bytes(b"x")
    (tmp_path / "secret.txt").write_text("outside")
    return tmp_path


def test_a_plain_relative_path_resolves_to_the_file(root: Path) -> None:
    found = resolve_archive_file(root, "chat/media/5.jpg")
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
        resolve_archive_file(root, relative)


@pytest.mark.skipif(os.name == "nt", reason="symlinks need privileges on Windows")
def test_a_link_as_the_file_or_on_the_way_is_never_followed(
    root: Path, tmp_path_factory: pytest.TempPathFactory
) -> None:
    outside = tmp_path_factory.mktemp("outside")
    (outside / "stolen.jpg").write_bytes(b"s")
    (root / "chat/media/6.jpg").symlink_to(outside / "stolen.jpg")
    (root / "chat/linked").symlink_to(outside, target_is_directory=True)
    with pytest.raises(UnsafePathError):
        resolve_archive_file(root, "chat/media/6.jpg")
    with pytest.raises(UnsafePathError):
        resolve_archive_file(root, "chat/linked/stolen.jpg")
    assert resolve_archive_file(root, "chat/media/5.jpg").is_file()
