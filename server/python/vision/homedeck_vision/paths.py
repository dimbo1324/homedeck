"""A path from a bus message is data: it names a storage part (`p2/...` after the first) and a
plain file under that part's archive. The rules are the shared ones, `Storage.resolve_media`."""

from pathlib import Path

from homedeck_common.storage import PartOfflineError, Storage, StorageError

__all__ = ["PartOfflineError", "UnsafePathError", "resolve_media_file"]


class UnsafePathError(Exception):
    """The file is outside the archive, behind a link, missing, not a plain file, or in a part
    the registry does not know."""


def resolve_media_file(storage: Storage, stored: str) -> Path:
    """The file a stored path names. A part that is not online raises `PartOfflineError`, which
    is not the file's fault: the job waits for the part. Anything else wrong with the path is
    an `UnsafePathError`."""
    try:
        return storage.resolve_media(stored)
    except PartOfflineError:
        raise
    except StorageError as error:
        raise UnsafePathError(str(error)) from error
