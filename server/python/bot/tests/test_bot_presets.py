import os
from pathlib import Path

import pytest
from common_helpers import Logs

from homedeck_bot.presets import (
    MAX_PROMPT_CHARS,
    MAX_TITLE_CHARS,
    PresetList,
    PresetStore,
    parse_presets,
)

EXAMPLE = Path(__file__).parents[2].parent / "deploy" / "config" / "presets.toml.example"


def one(**changes: str) -> str:
    fields = {"id": "week", "title": "A week", "prompt": "Report on the week."}
    fields.update(changes)
    body = "\n".join(f'{key} = "{value}"' for key, value in fields.items())
    return f"[[preset]]\n{body}\n"


def codes(parsed: PresetList) -> list[str]:
    return [problem.code for problem in parsed.problems]


class TestParsing:
    def test_a_preset_is_read_with_its_group(self) -> None:
        parsed = parse_presets(one(group="Main"))
        assert parsed.problems == ()
        (preset,) = parsed.presets
        assert (preset.id, preset.title, preset.prompt, preset.group) == (
            "week",
            "A week",
            "Report on the week.",
            "Main",
        )

    def test_the_group_is_optional_and_texts_are_trimmed(self) -> None:
        parsed = parse_presets(one(title="  Spaced  ", prompt="  Ask.  "))
        assert parsed.presets[0].group is None
        assert (parsed.presets[0].title, parsed.presets[0].prompt) == ("Spaced", "Ask.")

    def test_a_file_without_presets_is_an_empty_list_not_a_problem(self) -> None:
        assert parse_presets("# nothing here\n") == PresetList(())

    def test_the_order_of_the_file_is_kept(self) -> None:
        parsed = parse_presets(one(id="b") + one(id="a"))
        assert [preset.id for preset in parsed.presets] == ["b", "a"]

    @pytest.mark.parametrize("bad", ["", "Upper", "has-dash", "with space", "x" * 25, "рус"])
    def test_a_wrong_id_is_named_by_its_position(self, bad: str) -> None:
        parsed = parse_presets(one() + one(id=bad))
        assert codes(parsed) == ["bad_id"]
        assert parsed.problems[0].index == 2
        assert parsed.presets == ()

    def test_a_missing_id_is_wrong_too(self) -> None:
        assert codes(parse_presets('[[preset]]\ntitle = "t"\nprompt = "p"\n')) == ["bad_id"]

    def test_a_duplicate_id_names_the_id(self) -> None:
        parsed = parse_presets(one() + one(title="Other"))
        assert codes(parsed) == ["duplicate_id"]
        assert (parsed.problems[0].preset_id, parsed.problems[0].index) == ("week", 2)

    @pytest.mark.parametrize(
        ("changes", "code"),
        [
            ({"title": ""}, "bad_title"),
            ({"title": "t" * (MAX_TITLE_CHARS + 1)}, "bad_title"),
            ({"prompt": "   "}, "no_prompt"),
            ({"prompt": "p" * (MAX_PROMPT_CHARS + 1)}, "long_prompt"),
            ({"group": " "}, "bad_group"),
        ],
    )
    def test_each_field_is_checked(self, changes: dict[str, str], code: str) -> None:
        parsed = parse_presets(one(**changes))
        assert codes(parsed) == [code]
        assert parsed.problems[0].preset_id == "week"

    def test_the_longest_allowed_values_pass(self) -> None:
        text = one(title="t" * MAX_TITLE_CHARS, prompt="p" * MAX_PROMPT_CHARS, id="x" * 24)
        assert parse_presets(text).problems == ()

    def test_every_problem_is_reported_and_none_of_the_list_is_kept(self) -> None:
        parsed = parse_presets(one() + one(id="Bad") + one(id="week") + one(id="ok", prompt=""))
        assert codes(parsed) == ["bad_id", "duplicate_id", "no_prompt"]
        assert parsed.presets == ()

    def test_a_syntax_error_says_the_line(self) -> None:
        parsed = parse_presets('[[preset]]\nid = "a"\ntitle = \n')
        assert codes(parsed) == ["syntax"]
        assert parsed.problems[0].line == 3

    def test_a_syntax_error_does_not_quote_the_file(self) -> None:
        parsed = parse_presets('[[preset]]\nprompt = "SECRETWORDS" oops\n')
        assert "SECRETWORDS" not in repr(parsed)

    def test_preset_must_be_a_list_of_tables(self) -> None:
        assert codes(parse_presets('preset = "x"\n')) == ["not_a_list"]
        assert codes(parse_presets("preset = [1]\n")) == ["not_a_table"]


class TestShippedExample:
    def test_the_example_is_valid_with_fifteen_presets(self) -> None:
        parsed = parse_presets(EXAMPLE.read_text(encoding="utf-8"))
        assert parsed.problems == ()
        assert len(parsed.presets) == 15
        assert len({preset.id for preset in parsed.presets}) == 15

    def test_every_prompt_asks_for_links_and_says_what_to_do_without_data(self) -> None:
        for preset in parse_presets(EXAMPLE.read_text(encoding="utf-8")).presets:
            lowered = preset.prompt.lower()
            assert "ссыл" in lowered, preset.id
            assert "если" in lowered, preset.id

    def test_the_example_uses_lf_line_endings(self) -> None:
        assert b"\r" not in EXAMPLE.read_bytes()


class TestStore:
    def write(self, path: Path, text: str, bump: int = 0) -> None:
        path.write_text(text, encoding="utf-8")
        stamp = path.stat().st_mtime_ns + bump
        os.utime(path, ns=(stamp, stamp))

    def test_a_missing_file_is_a_problem_and_an_empty_list(self, tmp_path: Path) -> None:
        current = PresetStore(tmp_path / "presets.toml").current()
        assert current.presets == ()
        assert codes(current) == ["missing"]

    def test_the_file_is_read_and_a_change_is_used_at_once(self, tmp_path: Path) -> None:
        path = tmp_path / "presets.toml"
        store = PresetStore(path)
        self.write(path, one(id="first"))
        assert [p.id for p in store.current().presets] == ["first"]
        self.write(path, one(id="second") + one(id="third"), bump=1)
        assert [p.id for p in store.current().presets] == ["second", "third"]

    def test_an_unchanged_file_is_not_read_again(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        path = tmp_path / "presets.toml"
        self.write(path, one())
        store = PresetStore(path)
        store.current()
        reads = 0
        original = Path.read_text

        def counting(self: Path, *args: object, **kwargs: object) -> str:
            nonlocal reads
            reads += 1
            return original(self, *args, **kwargs)  # pyright: ignore[reportArgumentType]

        monkeypatch.setattr(Path, "read_text", counting)
        store.current()
        store.current()
        assert reads == 0

    def test_a_broken_file_keeps_the_last_good_list_and_says_what_is_wrong(
        self, tmp_path: Path
    ) -> None:
        path = tmp_path / "presets.toml"
        store = PresetStore(path)
        self.write(path, one(id="good"))
        store.current()
        self.write(path, one(id="BAD"), bump=1)
        current = store.current()
        assert [p.id for p in current.presets] == ["good"]
        assert codes(current) == ["bad_id"]

    def test_a_fixed_file_clears_the_problems(self, tmp_path: Path) -> None:
        path = tmp_path / "presets.toml"
        store = PresetStore(path)
        self.write(path, "[[preset]\n")
        assert codes(store.current()) == ["syntax"]
        self.write(path, one(id="fixed"), bump=1)
        current = store.current()
        assert current.problems == ()
        assert [p.id for p in current.presets] == ["fixed"]

    def test_a_deleted_file_keeps_the_last_good_list(self, tmp_path: Path) -> None:
        path = tmp_path / "presets.toml"
        store = PresetStore(path)
        self.write(path, one())
        store.current()
        path.unlink()
        current = store.current()
        assert [p.id for p in current.presets] == ["week"]
        assert codes(current) == ["missing"]

    def test_a_file_that_is_not_utf8_is_a_problem(self, tmp_path: Path) -> None:
        path = tmp_path / "presets.toml"
        path.write_bytes(b"\xff\xfe\x00bad")
        assert codes(PresetStore(path).current()) == ["unreadable"]

    def test_a_broken_file_is_logged_once_without_its_content(
        self, tmp_path: Path, logs: Logs
    ) -> None:
        logs.start("bot")
        path = tmp_path / "presets.toml"
        self.write(path, one(prompt="SECRETWORDS", title=""))
        store = PresetStore(path)
        store.current()
        store.current()
        warnings = [line for line in logs.lines() if line["level"] == "warn"]
        assert len(warnings) == 1
        assert "SECRETWORDS" not in str(logs.lines())
