import json
import logging

import pytest
from common_helpers import check_line

from homedeck_common.logging import (
    FORBIDDEN_KEYS,
    REDACTED,
    configure_logging,
    get_logger,
    parse_level,
    privacy_guard,
    scrub_text,
)
from homedeck_common.logging.levels import TRACE

BOT_TOKEN = "bot123456789:ABCdefGhIJKlmNoPQRsTUVwxyZ_0123456789"


class TestGuard:
    @pytest.mark.parametrize("key", sorted(FORBIDDEN_KEYS))
    def test_every_forbidden_key_is_dropped(self, key: str) -> None:
        out = privacy_guard(None, "info", {"event": "e", key: "value", "chat_id": 5})  # pyright: ignore[reportArgumentType]
        assert out[key] == REDACTED
        assert out["chat_id"] == 5

    @pytest.mark.parametrize("key", ["text", "phone", "code", "password", "token"])
    def test_the_case_of_the_key_does_not_matter(self, key: str) -> None:
        out = privacy_guard(None, "info", {"event": "e", key.upper(): "v"})  # pyright: ignore[reportArgumentType]
        assert out[key.upper()] == REDACTED

    def test_nested_mappings_and_lists_are_guarded(self) -> None:
        event = {"event": "e", "details": {"phone": "+1", "ok": 1, "deep": [{"password": "p"}]}}
        out = privacy_guard(None, "info", event)  # pyright: ignore[reportArgumentType]
        assert out["details"]["phone"] == REDACTED
        assert out["details"]["ok"] == 1
        assert out["details"]["deep"][0]["password"] == REDACTED

    def test_secrets_inside_strings_are_scrubbed(self) -> None:
        url = f"https://api.telegram.org/{BOT_TOKEN}/getMe"
        assert BOT_TOKEN not in scrub_text(url)
        assert "bot<redacted>" in scrub_text(url)
        assert "abcdef0123456789" not in scrub_text("Authorization: Bearer abcdef0123456789xyz")
        assert scrub_text("join t.me/+AbCdEfGh now") == "join t.me/+<redacted> now"
        assert scrub_text("t.me/joinchat/AbCd123") == "t.me/joinchat/<redacted>"
        assert scrub_text("plain text") == "plain text"

    def test_the_event_message_is_scrubbed_too(self) -> None:
        out = privacy_guard(None, "info", {"event": f"calling {BOT_TOKEN}"})  # pyright: ignore[reportArgumentType]
        assert BOT_TOKEN not in out["event"]

    def test_non_string_values_pass(self) -> None:
        out = privacy_guard(None, "info", {"event": "e", "n": 3, "f": 1.5, "none": None})  # pyright: ignore[reportArgumentType]
        assert (out["n"], out["f"], out["none"]) == (3, 1.5, None)


class TestParseLevel:
    @pytest.mark.parametrize(
        ("value", "expected"),
        [
            (None, logging.INFO),
            ("", logging.INFO),
            ("INFO", logging.INFO),
            ("debug", logging.DEBUG),
            ("trace", TRACE),
            ("warn", logging.WARNING),
            ("warning", logging.WARNING),
            ("error", logging.ERROR),
            ("critical", logging.CRITICAL),
            ("info,hyper=warn", logging.INFO),
            ("hyper=warn,debug", logging.DEBUG),
            ("hyper=warn", logging.INFO),
            ("nonsense", logging.INFO),
        ],
    )
    def test_levels(self, value: str | None, expected: int) -> None:
        assert parse_level(value) == expected


@pytest.mark.usefixtures("restore_logging")
class TestConfigured:
    def test_a_record_is_one_json_line_with_the_guard_applied(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        configure_logging("svc", {"LOG_LEVEL": "info"})
        get_logger("t").info("hello", text="SECRET MESSAGE", chat_id=7, token="tok")
        line = capsys.readouterr().out.strip().splitlines()[-1]
        record = json.loads(line)
        check_line(record)
        assert record["msg"] == "hello"
        assert record["target"] == "t"
        assert record["service"] == "svc"
        assert record["level"] == "info"
        assert record["chat_id"] == 7
        assert record["text"] == REDACTED
        assert record["token"] == REDACTED
        assert "SECRET MESSAGE" not in line
        assert record["ts"].endswith("Z")

    def test_the_level_filters(self, capsys: pytest.CaptureFixture[str]) -> None:
        configure_logging("svc", {"LOG_LEVEL": "error"})
        get_logger("t").warning("quiet")
        get_logger("t").error("loud")
        out = capsys.readouterr().out
        assert "quiet" not in out
        assert "loud" in out

    def test_standard_library_records_get_the_same_treatment(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        configure_logging("svc", {})
        logging.getLogger("lib").warning("calling %s", f"https://x/{BOT_TOKEN}/m")
        line = capsys.readouterr().out.strip().splitlines()[-1]
        assert BOT_TOKEN not in line
        assert json.loads(line)["service"] == "svc"

    def test_exceptions_are_scrubbed(self, capsys: pytest.CaptureFixture[str]) -> None:
        configure_logging("svc", {})
        try:
            raise RuntimeError(f"failed at {BOT_TOKEN}")  # noqa: TRY301
        except RuntimeError:
            get_logger("t").exception("boom")
        out = capsys.readouterr().out
        assert BOT_TOKEN not in out
        assert "boom" in out

    def test_plain_format_is_not_json(self, capsys: pytest.CaptureFixture[str]) -> None:
        configure_logging("svc", {"HOMEDECK_LOG_FORMAT": "plain"})
        get_logger("t").info("hello")
        line = capsys.readouterr().out.strip().splitlines()[-1]
        with pytest.raises(json.JSONDecodeError):
            json.loads(line)
        assert "hello" in line

    def test_chatty_libraries_are_held_at_warning(self) -> None:
        configure_logging("svc", {"LOG_LEVEL": "debug"})
        assert logging.getLogger("httpx").level == logging.WARNING
        assert logging.getLogger("nats").level == logging.WARNING
