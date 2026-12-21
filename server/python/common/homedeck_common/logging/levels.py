"""How much is logged, from `[logging]` of `server.toml` (`settings.rs`): wider by naming more
areas, deeper by raising a level. It is read again while the service runs, so neither needs a
restart."""

import logging as stdlib_logging
import re
import tomllib
from collections.abc import Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Final

TRACE: Final = 5
OFF: Final = 100
stdlib_logging.addLevelName(TRACE, "TRACE")

FILE_LEVELS: Final = {
    "off": OFF,
    "error": stdlib_logging.ERROR,
    "warn": stdlib_logging.WARNING,
    "info": stdlib_logging.INFO,
    "debug": stdlib_logging.DEBUG,
    "trace": TRACE,
}
PIN_LEVELS: Final = {
    **FILE_LEVELS,
    "warning": stdlib_logging.WARNING,
    "critical": stdlib_logging.CRITICAL,
}
DEFAULT_LEVEL: Final = "info"

# The names are Rust's too; one without modules here selects something only Rust has.
AREAS: Final[dict[str, tuple[str, ...]]] = {
    "bus": ("homedeck_common.bus",),
    "db": ("homedeck_common.db", "asyncpg"),
    "digest": ("homedeck_bot.digest",),
    "gpu": ("homedeck_common.gpu_lock",),
    "http": ("homedeck_common.clients", "httpx", "httpcore"),
    "llm": ("homedeck_common.llm", "homedeck_common.spending"),
    "privacy": ("homedeck_common.privacy",),
    "search": (),
    "telegram": ("aiogram",),
    "tools": (),
}

LIBRARIES: Final = (
    "PIL",
    "aiogram",
    "aiohttp",
    "asyncio",
    "asyncpg",
    "filelock",
    "httpcore",
    "httpx",
    "huggingface_hub",
    "nats",
    "pdfminer",
    "playwright",
    "pypdf",
    "redis",
    "sentence_transformers",
    "transformers",
    "urllib3",
)

_MODULE_PATH = re.compile(r"[A-Za-z0-9_.:]+")


def is_module_path(area: str) -> bool:
    return (("." in area) or ("::" in area) or ("_" in area)) and _MODULE_PATH.fullmatch(
        area
    ) is not None


def _level_name(value: object, where: str) -> str:
    if isinstance(value, str) and value in FILE_LEVELS:
        return value
    raise ValueError(f"{where}: not a log level")


@dataclass(frozen=True, slots=True, eq=True)
class LoggingConfig:
    level: str = DEFAULT_LEVEL
    starts: bool = False
    services: dict[str, str] = field(default_factory=dict[str, str])
    areas: dict[str, str] = field(default_factory=dict[str, str])

    @classmethod
    def parse(cls, section: Mapping[str, Any]) -> "LoggingConfig":
        """Raises `ValueError` or `TypeError` for a wrong value: the caller keeps what it had."""
        starts = section.get("starts", False)
        if not isinstance(starts, bool):
            raise TypeError("logging.starts: not a boolean")
        return cls(
            level=_level_name(section.get("level", DEFAULT_LEVEL), "logging.level"),
            starts=starts,
            services=_levels(section.get("services", {}), "logging.services"),
            areas=_levels(section.get("areas", {}), "logging.areas"),
        )

    def levels_for(self, service: str, pin: str | None = None) -> dict[str, int]:
        """Logger name to level; the empty name is the root. Libraries stay quiet unless an
        area (or a pinned directive) names them. A pin replaces the file's levels."""
        if pin is not None:
            return _pinned(pin)
        level = self.services.get(service, self.level)
        quiet = OFF if level == "off" else stdlib_logging.WARNING
        levels: dict[str, int] = {"": FILE_LEVELS[level]}
        levels.update(dict.fromkeys(LIBRARIES, quiet))
        for area, area_level in self.areas.items():
            for target in _targets(area):
                levels[target] = FILE_LEVELS[area_level]
        return levels

    def unknown_areas(self) -> list[str]:
        return [area for area in self.areas if area not in AREAS and not is_module_path(area)]


def _levels(value: object, where: str) -> dict[str, str]:
    if not isinstance(value, dict):
        raise TypeError(f"{where}: not a table")
    table: dict[Any, Any] = value  # pyright: ignore[reportUnknownVariableType]
    return {str(name): _level_name(level, f"{where}.{name}") for name, level in table.items()}


def _targets(area: str) -> tuple[str, ...]:
    if area in AREAS:
        return AREAS[area]
    if is_module_path(area):
        return (area.replace("::", "."),)
    return ()


def _pinned(pin: str) -> dict[str, int]:
    """`info`, or `info,httpx=debug`: the bare directive is the root, the others name loggers.
    A pin without a bare directive pins nothing for the root."""
    levels: dict[str, int] = {"": stdlib_logging.INFO}
    levels.update(dict.fromkeys(LIBRARIES, stdlib_logging.WARNING))
    for raw in pin.split(","):
        directive = raw.strip().lower()
        name, separator, level = directive.rpartition("=")
        if not directive or level not in PIN_LEVELS:
            continue
        levels["" if not separator else name.strip().replace("::", ".")] = PIN_LEVELS[level]
    return levels


def parse_level(value: str | None) -> int:
    """`LOG_LEVEL=INFO` or a RUST_LOG-like `info,hyper=warn`: the bare directive wins."""
    return _pinned(value or "")[""]


def read(server_toml: Path) -> LoggingConfig | None:
    """Only `[logging]`: the rest of the file is the service's own business, and a mistake
    there must not silence the log that would report it. A missing file is the defaults; a
    file that cannot be read or parsed is `None`."""
    try:
        text = server_toml.read_text(encoding="utf-8")
    except FileNotFoundError:
        return LoggingConfig()
    except OSError:
        return None
    try:
        section = tomllib.loads(text).get("logging", {})
        if not isinstance(section, dict):
            return None
        return LoggingConfig.parse(section)  # pyright: ignore[reportUnknownArgumentType]
    except (tomllib.TOMLDecodeError, ValueError, TypeError):
        return None
