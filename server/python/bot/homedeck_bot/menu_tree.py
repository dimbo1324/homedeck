"""The shape of `/menu`: groups of actions. An id names a group or an action and is unique in the
whole tree, because it is what a button carries and what the log calls it (`menu.<id>`).
Every command of the bot is an action here, under its own name."""

from dataclasses import dataclass
from typing import Final

HOME: Final = "home"
PROMPTS: Final = "prompts"

HOME_ENTRIES: Final = (
    "search_ask",
    PROMPTS,
    "digest_menu",
    "chats_menu",
    "stats",
    "upkeep",
    "settings_menu",
    "help_menu",
)

GROUP_ITEMS: Final[dict[str, tuple[str, ...]]] = {
    "search_ask": ("search", "ask"),
    "digest_menu": ("digest", "digests"),
    "chats_menu": ("chats", "add", "pause", "resume"),
    "stats": ("hot", "usage", "spending", "report"),
    "upkeep": ("status", "jobs", "logs", "media", "trim", "backup", "storage", "export", "cleanup"),
    "settings_menu": ("settings", "interests", "login", "logout"),
    "help_menu": ("help", "cancel"),
}

LOG_SERVICES: Final = (
    "collector",
    "indexer",
    "control-api",
    "agent",
    "analytics",
    "transcriber",
    "enricher",
    "vision",
    "linker",
    "bot",
    "litellm",
    "ollama",
    "nats",
    "valkey",
    "postgres",
)


@dataclass(frozen=True, slots=True)
class Choices:
    """An action that needs one value the bot knows how to offer, as buttons."""

    options: tuple[str, ...]
    per_row: int


CHOICES: Final[dict[str, Choices]] = {
    "hot": Choices(("day", "week", "month"), 3),
    "logs": Choices(LOG_SERVICES, 2),
    "trim": Choices(("10", "25", "50", "75"), 4),
}


def parent_of(item: str) -> str:
    for group, items in GROUP_ITEMS.items():
        if item in items:
            return group
    return HOME


def all_ids() -> list[str]:
    return [HOME, *HOME_ENTRIES, *(item for items in GROUP_ITEMS.values() for item in items)]
