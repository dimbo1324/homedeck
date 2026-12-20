"""Secrets come from Docker secrets (`/run/secrets/<name>`), never from `server.toml`.

Outside Docker the same name may be given as `<NAME>_FILE` (a path) or, last, as `<NAME>`
itself. The value never reaches a log: `repr` and `str` print a placeholder.
"""

import os
from collections.abc import Mapping
from pathlib import Path
from typing import NoReturn

from homedeck_common.errors import MissingSecretError, SecretReadError

SECRETS_DIR = Path("/run/secrets")


class SecretStr:
    __slots__ = ("_value",)

    def __init__(self, value: str) -> None:
        self._value = value

    def expose(self) -> str:
        return self._value

    def is_empty(self) -> bool:
        return not self._value

    def __repr__(self) -> str:
        return "SecretStr(<redacted>)"

    def __str__(self) -> str:
        return "<redacted>"

    def __format__(self, format_spec: str) -> str:
        return format(str(self), format_spec)

    def __eq__(self, other: object) -> bool:
        return isinstance(other, SecretStr) and self._value == other._value

    def __hash__(self) -> int:
        return hash(self._value)

    def __bool__(self) -> bool:
        return bool(self._value)

    def __reduce__(self) -> NoReturn:
        raise TypeError("a SecretStr is not serialised")


def env_name(name: str) -> str:
    return name.upper().replace("-", "_").replace(".", "_")


def read_secret(
    name: str,
    *,
    environ: Mapping[str, str] | None = None,
    secrets_dir: Path = SECRETS_DIR,
) -> SecretStr:
    secret = read_optional_secret(name, environ=environ, secrets_dir=secrets_dir)
    if secret is None:
        raise MissingSecretError(name, env_name(name))
    return secret


def read_optional_secret(
    name: str,
    *,
    environ: Mapping[str, str] | None = None,
    secrets_dir: Path = SECRETS_DIR,
) -> SecretStr | None:
    """A secret that is not configured at all is `None`; one that is configured but
    unreadable is an error."""
    env = os.environ if environ is None else environ
    docker = secrets_dir / name
    if docker.is_file():
        return _read_file(docker)
    variable = env_name(name)
    path = env.get(f"{variable}_FILE")
    if path is not None:
        return _read_file(Path(path))
    value = env.get(variable, "").strip()
    return SecretStr(value) if value else None


def _read_file(path: Path) -> SecretStr:
    try:
        return SecretStr(path.read_text(encoding="utf-8").strip())
    except OSError as error:
        raise SecretReadError(f"could not read {path}: {error.strerror or 'I/O error'}") from error
