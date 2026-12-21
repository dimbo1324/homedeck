# pyright: basic
import re
import tomllib
from pathlib import Path
from typing import Any
from zoneinfo import ZoneInfo

import pytest
from bot_helpers import OWNER, FakeBot, status_report

from homedeck_bot import __version__, views
from homedeck_bot.release_notes import RELEASES, Release
from homedeck_bot.whats_new import SETTINGS_KEY, announce, parse_version, releases_since, render

SERVER = Path(__file__).resolve().parents[3]
HEADING = re.compile(r"^## \[(\d+\.\d+\.\d+)\] - (\d{4}-\d{2}-\d{2})$", re.MULTILINE)

OLD = Release("0.1.0", "2026-12-01", "старое")
NEW = Release("0.2.0", "2026-12-20", "новое")
NEWER = Release("0.2.1", "2026-12-21", "ещё новее")
SERIES = (NEWER, NEW, OLD)


class SettingsPool:
    def __init__(self, announced: Any = None) -> None:
        self.announced = announced
        self.writes: list[tuple[Any, ...]] = []

    async def fetchval(self, _query: str, key: str) -> Any:
        assert key == SETTINGS_KEY
        return self.announced

    async def execute(self, _query: str, key: str, version: str) -> str:
        self.writes.append((key, version))
        self.announced = version
        return "INSERT 0 1"


@pytest.mark.parametrize(
    ("text", "expected"), [("1.2.3", (1, 2, 3)), (" 0.1.0 ", (0, 1, 0)), ("1.2", None), ("x", None)]
)
def test_a_version_is_three_numbers(text: str, expected: tuple[int, int, int] | None) -> None:
    assert parse_version(text) == expected


def test_nothing_is_new_on_a_fresh_installation_or_an_unmoved_version() -> None:
    assert releases_since(None, "0.2.1", SERIES) == []
    assert releases_since("0.2.1", "0.2.1", SERIES) == []
    assert releases_since("0.3.0", "0.2.1", SERIES) == []
    assert releases_since("0.1.0", "garbage", SERIES) == []


def test_every_release_after_the_announced_one_up_to_the_current_is_new() -> None:
    assert releases_since("0.1.0", "0.2.1", SERIES) == [NEWER, NEW]
    assert releases_since("0.2.0", "0.2.1", SERIES) == [NEWER]
    assert releases_since("0.1.0", "0.2.0", SERIES) == [NEW]


def test_the_text_names_the_version_and_each_release() -> None:
    text = render([NEWER, NEW], "0.2.1")
    assert "0.2.1" in text.splitlines()[0]
    assert text.index("ещё новее") < text.index("новое")


async def test_after_an_update_the_owners_are_told_once_and_the_version_is_kept() -> None:
    bot, pool = FakeBot(), SettingsPool("0.1.0")
    await announce(pool, bot, (OWNER,), "0.2.0", SERIES)  # pyright: ignore[reportArgumentType]
    assert len(bot.texts) == 1
    assert "0.2.0" in bot.texts[0]
    assert NEW.summary in bot.texts[0]
    assert NEWER.summary not in bot.texts[0]
    assert pool.writes == [(SETTINGS_KEY, "0.2.0")]
    await announce(pool, bot, (OWNER,), "0.2.0", SERIES)  # pyright: ignore[reportArgumentType]
    assert len(bot.texts) == 1


async def test_a_fresh_installation_only_records_the_version() -> None:
    bot, pool = FakeBot(), SettingsPool(None)
    await announce(pool, bot, (OWNER,), "0.1.0")  # pyright: ignore[reportArgumentType]
    assert bot.texts == []
    assert pool.writes == [(SETTINGS_KEY, "0.1.0")]


def test_the_version_is_the_same_everywhere() -> None:
    workspace = tomllib.loads((SERVER / "Cargo.toml").read_text(encoding="utf-8"))
    version = workspace["workspace"]["package"]["version"]
    assert version == __version__
    changelog = (SERVER / "CHANGELOG.md").read_text(encoding="utf-8")
    headings = HEADING.findall(changelog)
    assert headings[0][0] == version
    assert [found[0] for found in headings] == [release.version for release in RELEASES]
    assert [found[1] for found in headings] == [release.date for release in RELEASES]
    for package in (SERVER / "python").iterdir():
        project = package / "pyproject.toml"
        if project.is_file():
            assert (
                tomllib.loads(project.read_text(encoding="utf-8"))["project"]["version"] == version
            )
    for init in (SERVER / "python").glob("*/homedeck_*/__init__.py"):
        assert f'__version__ = "{version}"' in init.read_text(encoding="utf-8"), init


def test_the_status_shows_the_version_when_the_server_says_it() -> None:
    report = status_report().model_copy(update={"version": "0.1.0"})
    assert "Версия: 0.1.0" in views.status(report, ZoneInfo("UTC"))
    assert "Версия" not in views.status(status_report(), ZoneInfo("UTC"))
