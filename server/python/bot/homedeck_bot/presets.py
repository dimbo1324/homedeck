"""Prompt presets (Q72 item 3): ready questions the owner sends with one press. They are data,
a `presets.toml` in the config folder, read again whenever it changed, so adding one needs
neither a restart nor code. A broken file never replaces the last good list; what is wrong
with it is kept as problems (a line or a preset id), never as a traceback."""

import re
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Final, cast

from homedeck_common.logging import get_logger

log = get_logger(__name__)

ID_PATTERN: Final = re.compile(r"[a-z0-9_]{1,24}")
MAX_TITLE_CHARS: Final = 60
MAX_PROMPT_CHARS: Final = 4000
MAX_GROUP_CHARS: Final = 40
_LINE: Final = re.compile(r"\(at line (\d+)")


@dataclass(frozen=True, slots=True)
class Preset:
    id: str
    title: str
    prompt: str
    group: str | None = None


@dataclass(frozen=True, slots=True)
class PresetProblem:
    """`code` says what is wrong; `line` locates a syntax error, `preset_id` or `index` (the
    position in the file, from 1) a preset."""

    code: str
    line: int | None = None
    preset_id: str | None = None
    index: int | None = None


@dataclass(frozen=True, slots=True)
class PresetList:
    presets: tuple[Preset, ...]
    problems: tuple[PresetProblem, ...] = ()

    def get(self, preset_id: str) -> Preset | None:
        return next((preset for preset in self.presets if preset.id == preset_id), None)


def _text_field(table: dict[str, Any], key: str) -> str | None:
    value = table.get(key)
    return value.strip() if isinstance(value, str) else None


def _check(table: dict[str, Any], index: int, seen: set[str]) -> Preset | PresetProblem:
    raw_id = _text_field(table, "id")
    if raw_id is None or not ID_PATTERN.fullmatch(raw_id):
        return PresetProblem("bad_id", index=index, preset_id=raw_id and raw_id[:24])
    if raw_id in seen:
        return PresetProblem("duplicate_id", preset_id=raw_id, index=index)
    title = _text_field(table, "title")
    if not title or len(title) > MAX_TITLE_CHARS:
        return PresetProblem("bad_title", preset_id=raw_id, index=index)
    prompt = _text_field(table, "prompt")
    if not prompt:
        return PresetProblem("no_prompt", preset_id=raw_id, index=index)
    if len(prompt) > MAX_PROMPT_CHARS:
        return PresetProblem("long_prompt", preset_id=raw_id, index=index)
    group = table.get("group")
    if group is not None and (
        not isinstance(group, str) or not group.strip() or len(group.strip()) > MAX_GROUP_CHARS
    ):
        return PresetProblem("bad_group", preset_id=raw_id, index=index)
    seen.add(raw_id)
    return Preset(raw_id, title, prompt, group.strip() if isinstance(group, str) else None)


def parse_presets(text: str) -> PresetList:
    """Every problem of the file is reported, not only the first. With any problem the list
    is empty: the caller decides what to keep."""
    try:
        document = tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        found = _LINE.search(str(error))
        return PresetList(
            (), (PresetProblem("syntax", line=int(found.group(1)) if found else None),)
        )
    entries: Any = document.get("preset", [])
    if not isinstance(entries, list):
        return PresetList((), (PresetProblem("not_a_list"),))
    presets: list[Preset] = []
    problems: list[PresetProblem] = []
    seen: set[str] = set()
    for index, entry in enumerate(cast("list[Any]", entries), start=1):
        if not isinstance(entry, dict):
            problems.append(PresetProblem("not_a_table", index=index))
            continue
        checked = _check(cast("dict[str, Any]", entry), index, seen)
        if isinstance(checked, Preset):
            presets.append(checked)
        else:
            problems.append(checked)
    return PresetList((), tuple(problems)) if problems else PresetList(tuple(presets))


class PresetStore:
    """The file, read when its size or time changed. `current()` is the last good list plus
    the problems of the file as it is now (empty when it is fine)."""

    def __init__(self, path: Path) -> None:
        self._path = path
        self._signature: tuple[int, int] | None = None
        self._good: tuple[Preset, ...] = ()
        self._problems: tuple[PresetProblem, ...] = ()

    def current(self) -> PresetList:
        try:
            stat = self._path.stat()
        except OSError:
            self._signature = None
            self._note_problems((PresetProblem("missing"),))
            return PresetList(self._good, self._problems)
        signature = (stat.st_mtime_ns, stat.st_size)
        if signature != self._signature:
            self._signature = signature
            self._reload()
        return PresetList(self._good, self._problems)

    def _reload(self) -> None:
        try:
            text = self._path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            self._signature = None
            self._note_problems((PresetProblem("unreadable"),))
            return
        parsed = parse_presets(text)
        if parsed.problems:
            self._note_problems(parsed.problems)
            return
        self._good = parsed.presets
        self._problems = ()
        log.info("presets loaded", presets=len(self._good))

    def _note_problems(self, problems: tuple[PresetProblem, ...]) -> None:
        if problems != self._problems:
            log.warning("presets file has problems", problems=len(problems), first=problems[0].code)
        self._problems = problems
