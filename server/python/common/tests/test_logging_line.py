import asyncio
import json
import logging
from typing import Any

import pytest
from common_helpers import Logs, check_line
from pydantic import BaseModel, ValidationError

from homedeck_common.bus import HandlerFatal, HandlerRetry
from homedeck_common.errors import BusError
from homedeck_common.logging import (
    REDACTED,
    bind_context,
    get_logger,
    note,
    process,
    service,
    skipped,
    trace_id,
)

BOT_TOKEN = "bot123456789:ABCdefGhIJKlmNoPQRsTUVwxyZ_0123456789"
KEYS_OF_AN_INFO_LINE = ["ts", "level", "service", "target", "msg"]

log = get_logger("line_tests")


def finished(logs: Logs) -> list[dict[str, Any]]:
    return [line for line in logs.lines() if line["msg"] == "finished"]


class TestTheLine:
    def test_an_event_has_the_shape_of_the_contract(self, logs: Logs) -> None:
        logs.start("svc", LOG_LEVEL="info")
        log.info("hello", chat_id=7)
        line = logs.last()
        check_line(line)
        assert list(line) == [*KEYS_OF_AN_INFO_LINE, "chat_id"]
        assert (line["service"], line["target"], line["msg"]) == ("svc", "line_tests", "hello")

    @pytest.mark.parametrize(
        ("method", "expected"),
        [("debug", "debug"), ("info", "info"), ("warning", "warn"), ("error", "error")],
    )
    def test_the_level_names_are_the_contracts(
        self, logs: Logs, method: str, expected: str
    ) -> None:
        logs.start(LOG_LEVEL="debug")
        getattr(log, method)("x")
        assert logs.last()["level"] == expected
        check_line(logs.last())

    def test_the_timestamp_is_utc_with_microseconds(self, logs: Logs) -> None:
        logs.start()
        log.info("x")
        ts = logs.last()["ts"]
        assert ts.endswith("Z")
        assert len(ts.split(".")[1]) == len("123456Z")

    def test_a_library_record_takes_the_same_road(self, logs: Logs) -> None:
        logs.start("svc")
        logging.getLogger("some.library").warning("calling %s", "somewhere")
        line = logs.last()
        check_line(line)
        assert (line["level"], line["target"], line["msg"]) == (
            "warn",
            "some.library",
            "calling somewhere",
        )

    def test_a_logged_exception_says_what_and_where_but_not_the_traceback(self, logs: Logs) -> None:
        logs.start()
        try:
            raise BusError(f"failed at {BOT_TOKEN}")  # noqa: TRY301
        except BusError:
            log.exception("boom")
        line = logs.last()
        check_line(line)
        assert line["level"] == "error"
        assert line["error"] == "BusError: failed at bot<redacted>"
        assert line["location"].startswith("test_logging_line.py:")
        assert "Traceback" not in json.dumps(line)
        assert BOT_TOKEN not in json.dumps(line)

    def test_a_field_cannot_overwrite_the_frame_of_the_line(self, logs: Logs) -> None:
        logs.start("svc")
        log.info("real", level="x", service="other", msg="false", ts="never")
        line = logs.last()
        assert (line["level"], line["service"], line["msg"]) == ("info", "svc", "real")
        check_line(line)

    def test_context_bound_by_the_old_api_is_on_the_line(self, logs: Logs) -> None:
        logs.start()
        bind_context(chat_id=5)
        log.info("x")
        assert logs.last()["chat_id"] == 5

    def test_the_guard_applies_to_every_field_and_the_message(self, logs: Logs) -> None:
        logs.start()
        log.info(f"calling {BOT_TOKEN}", text="a message", nested={"phone": "+1", "n": 2})
        line = logs.last()
        assert line["text"] == REDACTED
        assert line["nested"] == {"phone": REDACTED, "n": 2}
        assert BOT_TOKEN not in json.dumps(line)

    def test_a_long_value_is_cut(self, logs: Logs) -> None:
        logs.start()
        log.info("x", detail="a" * 900)
        assert len(logs.last()["detail"]) == 501

    def test_the_plain_format_is_for_a_person(self, logs: Logs) -> None:
        logs.start(HOMEDECK_LOG_FORMAT="plain")
        log.info("hello", chat_id=3)
        text = logs.stream.getvalue().strip()
        assert "hello" in text
        assert "chat_id=3" in text
        with pytest.raises(json.JSONDecodeError):
            json.loads(text)


class TestOutcomes:
    async def test_a_process_that_finishes_says_ok_and_how_long(self, logs: Logs) -> None:
        logs.start()
        async with process("vision.job", sha256="ab"):
            pass
        (line,) = finished(logs)
        check_line(line)
        assert (line["process"], line["sha256"], line["outcome"]) == ("vision.job", "ab", "ok")
        assert line["level"] == "info"
        assert line["target"] == "test_logging_line"
        assert isinstance(line["elapsed_ms"], int)
        assert "error" not in line
        assert "within" not in line

    def test_a_plain_with_block_works_too(self, logs: Logs) -> None:
        logs.start()
        with process("indexer.part", part="p1"):
            note("rows", 4)
        (line,) = finished(logs)
        assert (line["outcome"], line["rows"], line["part"]) == ("ok", 4, "p1")

    async def test_a_note_is_a_field_of_the_closing_line_only(self, logs: Logs) -> None:
        logs.start()
        async with process("indexer.chat_sync", chat_id=1):
            log.info("inside")
            note("rows", 118)
            note("phone", "+59800000000")
            log.info("still inside")
        inside, still, done = logs.lines()
        assert "rows" not in inside
        assert "rows" not in still
        assert done["rows"] == 118
        assert done["phone"] == REDACTED

    async def test_nothing_to_do_is_skipped(self, logs: Logs) -> None:
        logs.start()
        async with process("enricher.topics"):
            skipped()
        assert finished(logs)[0]["outcome"] == "skipped"

    async def test_skipped_does_not_hide_a_failure(self, logs: Logs) -> None:
        logs.start()

        async def work() -> None:
            async with process("enricher.topics"):
                skipped()
                raise ValueError("bad")

        with pytest.raises(ValueError, match="bad"):
            await work()
        assert finished(logs)[0]["outcome"] == "failed"

    async def test_a_failure_is_logged_and_still_raised(self, logs: Logs) -> None:
        logs.start()
        with pytest.raises(BusError, match="no good"):
            async with process("linker.fetch", url_hash="u"):
                raise BusError("no good")
        (line,) = finished(logs)
        assert (line["outcome"], line["error"]) == ("failed", "BusError: no good")
        check_line(line)

    async def test_a_librarys_error_is_only_named_because_it_may_quote_its_input(
        self, logs: Logs
    ) -> None:
        class Message(BaseModel):
            msg_id: int

        logs.start()
        with pytest.raises(ValidationError, match="a private sentence"):
            async with process("bus.handle"):
                Message.model_validate({"msg_id": "a private sentence"})
        assert finished(logs)[0]["error"] == "ValidationError"
        try:
            Message.model_validate({"msg_id": "a private sentence"})
        except ValidationError:
            log.exception("a payload did not parse")
        assert logs.last()["error"] == "ValidationError"
        assert "private" not in json.dumps(logs.lines())

    async def test_the_error_is_guarded(self, logs: Logs) -> None:
        logs.start()
        with pytest.raises(BusError, match="calling"):
            async with process("linker.fetch"):
                raise BusError(f"calling https://user:hunter2@host/x with {BOT_TOKEN}")
        error = finished(logs)[0]["error"]
        assert "hunter2" not in error
        assert BOT_TOKEN not in error

    async def test_an_error_without_a_message_is_its_class(self, logs: Logs) -> None:
        logs.start()
        with pytest.raises(KeyError):
            async with process("x.y"):
                raise KeyError
        assert finished(logs)[0]["error"] == "KeyError"

    async def test_a_cancelled_process_is_unfinished(self, logs: Logs) -> None:
        logs.start()
        started = asyncio.Event()

        async def work() -> None:
            async with process("vision.job"):
                started.set()
                await asyncio.sleep(30)

        task = asyncio.create_task(work())
        await started.wait()
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task
        (line,) = finished(logs)
        assert line["outcome"] == "unfinished"
        assert "error" not in line

    @pytest.mark.parametrize(
        ("error", "outcome"),
        [(HandlerRetry("db is restarting"), "retry"), (HandlerFatal("gone"), "failed")],
    )
    async def test_a_handler_error_says_how_it_counts(
        self, logs: Logs, error: Exception, outcome: str
    ) -> None:
        logs.start()
        with pytest.raises(type(error)):
            async with process("bus.handle"):
                raise error
        (line,) = finished(logs)
        assert line["outcome"] == outcome
        assert line["error"].startswith(type(error).__name__)

    async def test_the_outcome_of_an_error_can_only_be_retry_or_failed(self, logs: Logs) -> None:
        class Odd(Exception):  # noqa: N818
            log_outcome = "ok"

        logs.start()
        with pytest.raises(Odd):
            async with process("x.y"):
                raise Odd
        assert finished(logs)[0]["outcome"] == "failed"

    def test_an_unknown_level_is_a_mistake(self) -> None:
        with pytest.raises(ValueError, match="level"):
            process("x.y", level="loud")

    def test_a_start_line_is_written_when_asked_for(self, logs: Logs) -> None:
        logs.start(toml="[logging]\nstarts = true\n")
        with process("indexer.chat_sync", chat_id=1):
            pass
        started, done = logs.lines()
        assert (started["msg"], done["msg"]) == ("started", "finished")
        assert started["process"] == "indexer.chat_sync"
        assert "outcome" not in started

    def test_no_start_line_by_default(self, logs: Logs) -> None:
        logs.start()
        with process("indexer.chat_sync"):
            pass
        assert logs.messages() == ["finished"]


class TestNesting:
    async def test_an_inner_process_names_those_around_it(self, logs: Logs) -> None:
        logs.start(LOG_LEVEL="debug")
        async with (
            process("digest.build", digest_id=3),
            process("digest.rank", level="debug"),
            process("llm.chat", level="debug", model="smart"),
        ):
            pass
        llm, rank, build = logs.lines()
        assert llm["process"] == "llm.chat"
        assert llm["within"] == "digest.build > digest.rank"
        assert rank["within"] == "digest.build"
        assert "within" not in build

    def test_debug_steps_are_dropped_at_info(self, logs: Logs) -> None:
        logs.start()
        with process("digest.build"), process("digest.rank", level="debug"):
            pass
        assert [line["process"] for line in logs.lines()] == ["digest.build"]

    async def test_every_line_inside_carries_the_fields_of_all_the_processes(
        self, logs: Logs
    ) -> None:
        logs.start(LOG_LEVEL="debug")
        async with (
            process("indexer.chat_sync", chat_id=-100, part="a"),
            process("indexer.part_read", level="debug", part="b", rows=9),
        ):
            log.info("inside")
        inside, part_read, sync = logs.lines()
        assert (inside["chat_id"], inside["part"], inside["rows"]) == (-100, "b", 9)
        assert inside["process"] == "indexer.part_read"
        assert inside["within"] == "indexer.chat_sync"
        assert (part_read["chat_id"], part_read["part"]) == (-100, "b")
        assert (sync["chat_id"], sync["part"]) == (-100, "a")
        assert "rows" not in sync

    async def test_nothing_is_inherited_after_the_process_ends(self, logs: Logs) -> None:
        logs.start()
        async with process("a.b", chat_id=1):
            pass
        log.info("after")
        line = logs.last()
        assert "process" not in line
        assert "chat_id" not in line

    async def test_it_holds_across_awaits_and_into_tasks_started_inside(self, logs: Logs) -> None:
        logs.start()

        async def child() -> None:
            await asyncio.sleep(0)
            log.info("child")

        async with process("a.b", chat_id=1):
            await asyncio.sleep(0)
            await asyncio.create_task(child())
        child_line = logs.lines()[0]
        assert (child_line["msg"], child_line["process"], child_line["chat_id"]) == (
            "child",
            "a.b",
            1,
        )

    async def test_concurrent_tasks_do_not_see_each_other(self, logs: Logs) -> None:
        logs.start()
        gate = asyncio.Event()

        async def work(chat_id: int, wait: bool) -> None:
            async with process("a.b", chat_id=chat_id):
                if wait:
                    await gate.wait()
                else:
                    gate.set()
                log.info("working")

        await asyncio.gather(work(1, True), work(2, False))
        working = {line["chat_id"] for line in logs.lines() if line["msg"] == "working"}
        assert working == {1, 2}
        for line in logs.lines():
            assert line["process"] == "a.b"
            assert line["chat_id"] in {1, 2}

    async def test_a_note_goes_to_the_innermost_running_process(self, logs: Logs) -> None:
        logs.start()
        async with process("a.outer"):
            async with process("a.inner"):
                note("n", 1)
            note("m", 2)
        inner, outer = logs.lines()
        assert (inner["n"], "m" in inner) == (1, False)
        assert (outer["m"], "n" in outer) == (2, False)

    def test_an_enabled_process_inside_a_disabled_one_still_works(self, logs: Logs) -> None:
        logs.start()
        with process("quiet.outer", level="trace", hidden=1), process("loud.inner", chat_id=2):
            note("rows", 3)
        (line,) = logs.lines()
        assert line["process"] == "loud.inner"
        assert "within" not in line
        assert "hidden" not in line
        assert line["rows"] == 3

    def test_a_note_in_a_disabled_process_does_not_reach_the_one_around_it(
        self, logs: Logs
    ) -> None:
        logs.start()
        with process("a.outer"):
            with process("a.step", level="debug"):
                note("leak", 1)
                skipped()
            note("kept", 1)
        (line,) = logs.lines()
        assert line["kept"] == 1
        assert "leak" not in line
        assert line["outcome"] == "ok"

    def test_a_disabled_process_writes_nothing_and_keeps_no_state(self, logs: Logs) -> None:
        logs.start()
        with process("a.step", level="trace", chat_id=1):
            log.info("inside")
        assert logs.messages() == ["inside"]
        assert "process" not in logs.last()


class TestTheService:
    async def test_it_says_how_it_started_and_that_it_stopped(self, logs: Logs) -> None:
        async def run() -> int:
            log.info("working")
            return 0

        await service(
            "svc", "1.2.3", run, {"HOMEDECK_CONFIG_DIR": str(logs.directory)}, logs.stream
        )
        starting, working, stopped = logs.lines()
        assert starting["msg"] == "starting"
        assert (starting["version"], starting["log_level"], starting["log_pinned"]) == (
            "1.2.3",
            "info",
            False,
        )
        assert working["msg"] == "working"
        assert (stopped["msg"], stopped["level"]) == ("stopped", "info")
        for line in logs.lines():
            check_line(line)

    async def test_the_pin_is_said(self, logs: Logs) -> None:
        async def run() -> int:
            return 0

        environ = {"HOMEDECK_CONFIG_DIR": str(logs.directory), "LOG_LEVEL": "debug"}
        await service("svc", "1", run, environ, logs.stream)
        starting = logs.lines()[0]
        assert (starting["log_level"], starting["log_pinned"]) == ("debug", True)

    async def test_a_failing_exit_code_is_an_error_line(self, logs: Logs) -> None:
        async def run() -> int:
            return 1

        result = await service(
            "svc", "1", run, {"HOMEDECK_CONFIG_DIR": str(logs.directory)}, logs.stream
        )
        assert result == 1
        stopped = logs.last()
        assert (stopped["msg"], stopped["level"], stopped["exit_code"]) == (
            "stopped by an error",
            "error",
            1,
        )

    async def test_an_exception_is_logged_and_raised(self, logs: Logs) -> None:
        async def run() -> int:
            raise BusError("no database")

        with pytest.raises(BusError, match="no database"):
            await service(
                "svc", "1", run, {"HOMEDECK_CONFIG_DIR": str(logs.directory)}, logs.stream
            )
        stopped = logs.last()
        assert (stopped["msg"], stopped["error"]) == (
            "stopped by an error",
            "BusError: no database",
        )

    async def test_the_trace_of_a_scope_is_on_the_lines(self, logs: Logs) -> None:
        logs.start()
        with trace_id.scope("trace-1"):
            async with process("a.b"):
                log.info("x")
        assert {line["trace"] for line in logs.lines()} == {"trace-1"}
