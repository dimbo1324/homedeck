"""After an update the bot says once what changed (Q73 item 14). The version it last told is
kept in `settings` (`bot.announced_version`); the first start on a fresh installation only
records the version, since nothing changed for the owner."""

import re
from collections.abc import Sequence
from typing import Any, Final

import asyncpg
from aiogram import Bot

from homedeck_bot import __version__, texts
from homedeck_bot.consumers import to_owners
from homedeck_bot.fmt import esc
from homedeck_bot.release_notes import RELEASES, Release
from homedeck_bot.replies import send_html
from homedeck_common.logging import get_logger, note, process, skipped

log = get_logger(__name__)

SETTINGS_KEY: Final = "bot.announced_version"
_VERSION: Final = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")


def parse_version(text: str) -> tuple[int, int, int] | None:
    found = _VERSION.match(text.strip())
    return (int(found[1]), int(found[2]), int(found[3])) if found else None


def releases_since(
    announced: str | None, current: str, releases: Sequence[Release] = RELEASES
) -> list[Release]:
    """The releases after `announced` up to and including `current`, newest first. Nothing
    for a fresh installation (`announced` is None) or a version that did not move."""
    new = parse_version(current)
    old = parse_version(announced) if announced is not None else None
    if new is None or old is None or new <= old:
        return []
    return [
        release
        for release in releases
        if (version := parse_version(release.version)) is not None and old < version <= new
    ]


def render(releases: Sequence[Release], current: str) -> str:
    lines = [texts.WHATS_NEW_TITLE.format(version=esc(current)), ""]
    for release in releases:
        lines.append(f"<b>{esc(release.version)}</b> ({esc(release.date)})")
        lines.append(esc(release.summary))
        lines.append("")
    return "\n".join(lines).rstrip()


async def announce(
    pool: "asyncpg.Pool[Any]",
    bot: Bot,
    owners: tuple[int, ...],
    current: str = __version__,
    releases: Sequence[Release] = RELEASES,
) -> None:
    """Tells the owners what is new since the version last told, then remembers `current`."""
    async with process("bot.whats_new", version=current):
        announced = await pool.fetchval("SELECT value FROM settings WHERE key = $1", SETTINGS_KEY)
        previous = announced if isinstance(announced, str) else None
        if previous == current:
            skipped()
            return
        news = releases_since(previous, current, releases)
        note("releases", len(news))
        if news:
            text = render(news, current)
            await to_owners(bot, owners, lambda owner: send_html(bot, owner, text))
        else:
            skipped()
        await pool.execute(
            "INSERT INTO settings (key, value) VALUES ($1, to_jsonb($2::text)) "
            "ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
            SETTINGS_KEY,
            current,
        )
