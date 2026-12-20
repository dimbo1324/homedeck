"""A path from a bus message is data: it must stay inside the archive and name a plain file."""

from pathlib import Path, PurePosixPath


class UnsafePathError(Exception):
    """The file is outside the archive, behind a link, missing, or not a plain file."""


def resolve_archive_file(root: Path, relative: str) -> Path:
    """`relative` is a `/`-separated path under the archive root. Absolute paths, `..`, links
    on the way (invariant I7) and anything that resolves outside the root are refused."""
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
