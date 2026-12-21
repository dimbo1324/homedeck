import asyncio
import logging
from pathlib import Path

import pytest
from common_helpers import GUARD_CONTRACT, Logs

from homedeck_common.logging import (
    FORBIDDEN_KEYS,
    REDACTED,
    configure_logging,
    follow,
    get_logger,
    guard,
    refresh,
    scrub_text,
    settings,
)
from homedeck_common.logging.guard import MAX_VALUE_CHARS, describe_error
from homedeck_common.logging.levels import AREAS, OFF, TRACE, LoggingConfig, read
from homedeck_common.logging.runtime import is_pinned

log = get_logger("settings_tests")


class TestGuardContract:
    def test_the_forbidden_list_is_the_contract(self) -> None:
        assert set(GUARD_CONTRACT["forbidden_fields"]) == set(FORBIDDEN_KEYS)

    def test_the_redaction_and_the_cap_are_the_contracts(self) -> None:
        assert GUARD_CONTRACT["redacted"] == REDACTED
        assert GUARD_CONTRACT["max_value_chars"] == MAX_VALUE_CHARS

    @pytest.mark.parametrize("name", GUARD_CONTRACT["forbidden_fields"])
    def test_every_name_of_the_contract_loses_its_value(self, name: str) -> None:
        assert guard(name, "secret value") == REDACTED
        assert guard(name.upper(), 5) == REDACTED

    def test_a_name_outside_the_contract_keeps_its_value(self) -> None:
        assert guard("chat_id", -100) == -100
        assert guard("sha256", "ab") == "ab"

    def test_a_string_is_cut_at_the_cap_with_an_ellipsis(self) -> None:
        cut = scrub_text("a" * 800)
        assert cut == "a" * MAX_VALUE_CHARS + "…"
        assert scrub_text("a" * MAX_VALUE_CHARS) == "a" * MAX_VALUE_CHARS

    @pytest.mark.parametrize(
        ("text", "expected"),
        [
            ("bot123456789:ABCdefGhIJKlmNoPQRsTUVwxyZ_0123", "bot<redacted>"),
            ("Authorization: Bearer abcdef0123456789", "Authorization: Bearer <redacted>"),
            ("see t.me/+AbCdEf12", "see t.me/+<redacted>"),
            ("t.me/joinchat/AbCdEf12", "t.me/joinchat/<redacted>"),
            ("postgres://user:pw0rd@db:5432/x", "postgres://<redacted>@db:5432/x"),
            ("nothing to cut", "nothing to cut"),
        ],
    )
    def test_credentials_are_cut_out_of_strings(self, text: str, expected: str) -> None:
        assert scrub_text(text) == expected

    def test_nested_values_are_guarded(self) -> None:
        out = guard("details", {"phone": "+1", "list": [{"token": "t", "ok": 1}]})
        assert out == {"phone": REDACTED, "list": [{"token": REDACTED, "ok": 1}]}

    def test_our_own_error_is_described_and_a_library_s_is_only_named(self) -> None:
        class OurError(Exception):
            __module__ = "homedeck_common.x"

        assert describe_error(OurError("no listener")) == "OurError: no listener"
        assert describe_error(ValueError("the value was +598...")) == "ValueError"


class TestConfig:
    def test_defaults(self) -> None:
        config = LoggingConfig.parse({})
        assert (config.level, config.starts, config.services, config.areas) == (
            "info",
            False,
            {},
            {},
        )

    def test_a_full_section(self) -> None:
        config = LoggingConfig.parse(
            {
                "level": "warn",
                "starts": True,
                "services": {"vision": "debug"},
                "areas": {"bus": "trace"},
            }
        )
        assert config.starts is True
        assert config.services == {"vision": "debug"}
        assert config.areas == {"bus": "trace"}

    @pytest.mark.parametrize(
        "section",
        [
            {"level": "loud"},
            {"level": 3},
            {"starts": "yes"},
            {"services": ["a"]},
            {"areas": {"bus": "warning"}},
            {"services": {"vision": 1}},
        ],
    )
    def test_wrong_values_are_refused(self, section: dict[str, object]) -> None:
        with pytest.raises((ValueError, TypeError)):
            LoggingConfig.parse(section)

    def test_read_takes_only_the_logging_section(self, tmp_path: Path) -> None:
        path = tmp_path / "server.toml"
        path.write_text('[owner]\nx = 1\n[logging]\nlevel = "debug"\n', encoding="utf-8")
        config = read(path)
        assert config is not None
        assert config.level == "debug"

    def test_a_missing_file_is_the_defaults(self, tmp_path: Path) -> None:
        assert read(tmp_path / "none.toml") == LoggingConfig()

    @pytest.mark.parametrize("text", ["[logging\n", '[logging]\nlevel = "x"\n', "logging = 3\n"])
    def test_a_file_that_does_not_parse_is_none(self, tmp_path: Path, text: str) -> None:
        path = tmp_path / "server.toml"
        path.write_text(text, encoding="utf-8")
        assert read(path) is None

    def test_levels_per_service_and_area(self) -> None:
        config = LoggingConfig.parse(
            {"level": "info", "services": {"vision": "debug"}, "areas": {"bus": "trace"}}
        )
        other = config.levels_for("bot")
        vision = config.levels_for("vision")
        assert other[""] == logging.INFO
        assert vision[""] == logging.DEBUG
        assert other["homedeck_common.bus"] == TRACE
        assert other["httpx"] == logging.WARNING

    def test_off_silences_the_libraries_too(self) -> None:
        levels = LoggingConfig.parse({"level": "off"}).levels_for("bot")
        assert levels[""] == OFF
        assert levels["httpx"] == OFF

    def test_every_area_name_of_rust_is_known(self) -> None:
        assert set(AREAS) == {
            "bus",
            "db",
            "digest",
            "gpu",
            "http",
            "llm",
            "privacy",
            "search",
            "telegram",
            "tools",
        }

    def test_a_module_path_is_an_area_and_a_bare_word_is_not(self) -> None:
        config = LoggingConfig.parse(
            {
                "areas": {
                    "homedeck_bot.x": "debug",
                    "server_tools::search": "trace",
                    "nonsense": "debug",
                }
            }
        )
        assert config.unknown_areas() == ["nonsense"]
        levels = config.levels_for("bot")
        assert levels["homedeck_bot.x"] == logging.DEBUG
        assert levels["server_tools.search"] == TRACE

    def test_a_pin_replaces_the_file(self) -> None:
        config = LoggingConfig.parse({"level": "error"})
        levels = config.levels_for("bot", "debug,httpx=info")
        assert levels[""] == logging.DEBUG
        assert levels["httpx"] == logging.INFO
        assert levels["asyncpg"] == logging.WARNING


class TestApplied:
    def test_the_file_sets_the_levels_at_start(self, logs: Logs) -> None:
        logs.start(toml='[logging]\nlevel = "warn"\n[logging.areas]\nbus = "debug"\n')
        assert logging.getLogger().level == logging.WARNING
        assert logging.getLogger("homedeck_common.bus").level == logging.DEBUG
        assert logging.getLogger("httpx").level == logging.WARNING
        log.info("quiet")
        logging.getLogger("homedeck_common.bus").debug("heard")
        assert logs.messages() == ["heard"]

    def test_a_service_can_be_deeper_than_the_rest(self, logs: Logs) -> None:
        toml = '[logging]\nlevel = "info"\n[logging.services]\nvision = "debug"\n'
        logs.start("vision", toml=toml)
        assert logging.getLogger().level == logging.DEBUG
        logs.start("bot")
        assert logging.getLogger().level == logging.INFO

    def test_a_changed_file_is_applied_by_refresh(self, logs: Logs) -> None:
        logs.start(toml='[logging]\nlevel = "info"\n')
        assert refresh() is False
        logs.server_toml.write_text(
            '[logging]\nlevel = "debug"\n[logging.areas]\nllm = "trace"\n', encoding="utf-8"
        )
        assert refresh() is True
        assert logging.getLogger().level == logging.DEBUG
        assert logging.getLogger("homedeck_common.llm").level == TRACE
        assert settings().level == "debug"
        applied = logs.last()
        assert (applied["msg"], applied["log_level"]) == ("log settings applied", "debug")
        assert refresh() is False

    def test_an_area_taken_out_of_the_file_goes_back(self, logs: Logs) -> None:
        logs.start(toml='[logging.areas]\nbus = "trace"\n')
        assert logging.getLogger("homedeck_common.bus").level == TRACE
        logs.server_toml.write_text("[logging]\n", encoding="utf-8")
        assert refresh() is True
        assert logging.getLogger("homedeck_common.bus").level == logging.NOTSET

    def test_a_broken_file_keeps_the_last_settings(self, logs: Logs) -> None:
        logs.start(toml='[logging]\nlevel = "debug"\n')
        logs.server_toml.write_text("[logging\nlevel = ", encoding="utf-8")
        assert refresh() is False
        assert logging.getLogger().level == logging.DEBUG
        logs.server_toml.write_text('[logging]\nlevel = "nope"\n', encoding="utf-8")
        assert refresh() is False
        assert settings().level == "debug"

    def test_starts_follows_the_file(self, logs: Logs) -> None:
        from homedeck_common.logging import process

        logs.start()
        logs.server_toml.write_text("[logging]\nstarts = true\n", encoding="utf-8")
        refresh()
        with process("a.b"):
            pass
        assert logs.messages()[-3:] == ["log settings applied", "started", "finished"]

    def test_an_unknown_area_is_reported_once(self, logs: Logs) -> None:
        logs.start(toml='[logging.areas]\nnonsense = "debug"\n')
        assert [item["msg"] for item in logs.lines()].count("unknown log areas are ignored") == 1
        assert logs.lines()[0]["areas"] == "nonsense"
        assert refresh() is False
        logs.server_toml.write_text(
            '[logging]\nlevel = "debug"\n[logging.areas]\nnonsense = "debug"\n', encoding="utf-8"
        )
        assert refresh() is True
        assert [item["msg"] for item in logs.lines()].count("unknown log areas are ignored") == 2

    @pytest.mark.parametrize("variable", ["LOG_LEVEL", "RUST_LOG"])
    def test_a_pin_wins_and_the_file_is_not_followed(self, logs: Logs, variable: str) -> None:
        logs.start(toml='[logging]\nlevel = "error"\n', **{variable: "debug,httpx=info"})
        assert is_pinned()
        assert logging.getLogger().level == logging.DEBUG
        assert logging.getLogger("httpx").level == logging.INFO
        logs.server_toml.write_text('[logging]\nlevel = "trace"\n', encoding="utf-8")
        assert refresh() is False
        assert logging.getLogger().level == logging.DEBUG

    def test_a_blank_pin_is_no_pin(self, logs: Logs) -> None:
        logs.start(LOG_LEVEL="  ")
        assert not is_pinned()

    async def test_the_follower_applies_a_change_while_the_loop_runs(self, logs: Logs) -> None:
        logs.start(toml='[logging]\nlevel = "info"\n')
        logs.server_toml.write_text('[logging]\nlevel = "debug"\n', encoding="utf-8")
        task = asyncio.create_task(follow(0.01))
        await asyncio.sleep(0.1)
        task.cancel()
        assert logging.getLogger().level == logging.DEBUG

    async def test_a_loop_makes_configure_start_the_follower(self, logs: Logs) -> None:
        logs.start()
        names = {task.get_name() for task in asyncio.all_tasks()}
        assert "log-settings" in names
        logs.start(LOG_LEVEL="info")
        await asyncio.sleep(0)
        assert "log-settings" not in {task.get_name() for task in asyncio.all_tasks()}

    def test_configure_without_a_pin_reads_the_environment_only_once(
        self, logs: Logs, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setenv("LOG_LEVEL", "error")
        configure_logging("svc", {"HOMEDECK_CONFIG_DIR": str(logs.directory)}, stream=logs.stream)
        assert not is_pinned()
