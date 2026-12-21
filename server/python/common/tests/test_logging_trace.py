# pyright: reportPrivateUsage=false
import asyncio
from types import SimpleNamespace
from typing import Any

import httpx
import pytest
import respx
from common_helpers import (
    CHAT_VIEW,
    FakeBus,
    FakeNatsMsg,
    Logs,
    RecordingSink,
    check_line,
    envelope_bytes,
)

from homedeck_common import bus as bus_module
from homedeck_common.api import AddChat
from homedeck_common.bus import Bus, Delivery, HandlerFatal, HandlerRetry, _process, _Tally
from homedeck_common.clients import ControlApiClient
from homedeck_common.events import Alert, AlertLevel, Envelope
from homedeck_common.logging import trace_id
from homedeck_common.secrets import SecretStr


class FakeJs:
    def __init__(self) -> None:
        self.headers: list[dict[str, str]] = []

    async def publish(self, subject: str, payload: bytes, **kwargs: Any) -> Any:
        self.headers.append(kwargs["headers"])
        return SimpleNamespace(duplicate=False)


class FakeClient:
    def __init__(self) -> None:
        self.js = FakeJs()

    def jetstream(self) -> FakeJs:
        return self.js


def envelope() -> Envelope[Alert]:
    return Envelope[Alert].new(
        "evt.alert.info", "svc", Alert(level=AlertLevel.INFO, code="c", service="s", message="m")
    )


class TestAccept:
    @pytest.mark.parametrize("received", ["01JFX9K3Q8C4V2", "a", "a-b_c", "A" * 64, "0" * 26])
    def test_an_id_that_looks_like_one_is_kept(self, received: str) -> None:
        assert trace_id.accept(received) == received

    @pytest.mark.parametrize(
        "received",
        [None, "", "A" * 65, "has space", "line\nbreak", "a.b", "ключ", "x\n", "<script>", "a/b"],
    )
    def test_anything_else_is_replaced_by_a_new_id(self, received: str | None) -> None:
        accepted = trace_id.accept(received)
        assert accepted != received
        assert len(accepted) == 26

    def test_new_ids_differ(self) -> None:
        assert trace_id.new_id() != trace_id.new_id()


class TestCurrent:
    def test_none_outside_a_scope_and_new_where_work_begins(self) -> None:
        assert trace_id.current() is None
        assert trace_id.current_or_new() != trace_id.current_or_new()

    def test_a_scope_sets_and_restores(self) -> None:
        with trace_id.scope("t1"):
            assert trace_id.current() == "t1"
            assert trace_id.current_or_new() == "t1"
            with trace_id.scope("t2"):
                assert trace_id.current() == "t2"
            assert trace_id.current() == "t1"
        assert trace_id.current() is None

    async def test_it_holds_across_awaits_and_into_tasks(self) -> None:
        async def child() -> str | None:
            await asyncio.sleep(0)
            return trace_id.current()

        with trace_id.scope("t1"):
            await asyncio.sleep(0)
            assert await asyncio.create_task(child()) == "t1"
        assert trace_id.current() is None


class TestPublish:
    async def test_the_current_trace_goes_in_the_header(self) -> None:
        client = FakeClient()
        bus = Bus(client, "svc")  # pyright: ignore[reportArgumentType]
        item = envelope()
        with trace_id.scope("trace-7"):
            await bus.publish("evt.alert.info", item)
        assert client.js.headers == [{"Nats-Msg-Id": item.id, "Homedeck-Trace": "trace-7"}]

    async def test_work_that_begins_here_gets_a_new_trace(self) -> None:
        client = FakeClient()
        bus = Bus(client, "svc")  # pyright: ignore[reportArgumentType]
        await bus.publish("evt.alert.info", envelope())
        sent = client.js.headers[0]["Homedeck-Trace"]
        assert trace_id.accept(sent) == sent

    async def test_a_publish_is_a_debug_process(self, logs: Logs) -> None:
        logs.start(LOG_LEVEL="debug")
        bus = Bus(FakeClient(), "svc")  # pyright: ignore[reportArgumentType]
        item = envelope()
        await bus.publish("evt.alert.info", item)
        (line,) = logs.lines()
        check_line(line)
        assert (line["process"], line["outcome"], line["level"]) == ("bus.publish", "ok", "debug")
        assert (line["subject"], line["event_id"]) == ("evt.alert.info", item.id)

    async def test_nothing_at_info(self, logs: Logs) -> None:
        logs.start()
        await Bus(FakeClient(), "svc").publish("s", envelope())  # pyright: ignore[reportArgumentType]
        assert logs.lines() == []


class TestConsume:
    async def consume(
        self,
        header: str | None,
        handler: Any,
        *,
        delivered: int = 1,
    ) -> FakeNatsMsg:
        msg = FakeNatsMsg(envelope_bytes({}), delivered=delivered)
        if header is not None:
            msg.headers = {"Homedeck-Trace": header}  # pyright: ignore[reportAttributeAccessIssue]
        await _process(
            FakeBus(),  # pyright: ignore[reportArgumentType]
            "S",
            msg,  # pyright: ignore[reportArgumentType]
            handler,
            RecordingSink(),
            "consumer-x",
        )
        return msg

    async def test_the_handler_works_under_the_senders_trace(self) -> None:
        seen: list[str | None] = []

        async def handler(_: Delivery) -> None:
            seen.append(trace_id.current())

        await self.consume("sender-trace", handler)
        assert seen == ["sender-trace"]
        assert trace_id.current() is None

    @pytest.mark.parametrize("header", [None, "bad header", "x" * 70])
    async def test_without_a_usable_header_the_trace_is_new(self, header: str | None) -> None:
        seen: list[str | None] = []

        async def handler(_: Delivery) -> None:
            seen.append(trace_id.current())

        await self.consume(header, handler)
        assert seen[0] is not None
        assert seen[0] != header
        assert len(seen[0]) == 26

    async def test_a_message_published_by_the_handler_carries_the_trace_on(self) -> None:
        client = FakeClient()
        bus = Bus(client, "svc")  # pyright: ignore[reportArgumentType]

        async def handler(_: Delivery) -> None:
            await bus.publish("evt.alert.info", envelope())

        await self.consume("chain-1", handler)
        assert client.js.headers[0]["Homedeck-Trace"] == "chain-1"

    async def test_the_handle_line_has_the_trace_and_the_message_facts(self, logs: Logs) -> None:
        logs.start(LOG_LEVEL="debug")

        async def handler(_: Delivery) -> None:
            return None

        await self.consume("t-9", handler, delivered=2)
        line = next(item for item in logs.lines() if item["msg"] == "finished")
        check_line(line)
        assert line["process"] == "bus.handle"
        assert line["trace"] == "t-9"
        assert (line["consumer"], line["subject"], line["attempt"]) == (
            "consumer-x",
            "digest.draft",
            2,
        )
        assert line["outcome"] == "ok"

    async def test_no_handle_line_at_info(self, logs: Logs) -> None:
        logs.start()

        async def handler(_: Delivery) -> None:
            return None

        await self.consume(None, handler)
        assert logs.lines() == []

    @pytest.mark.parametrize(
        ("error", "outcome"),
        [
            (HandlerRetry("later"), "retry"),
            (HandlerFatal("never"), "failed"),
            (ValueError("x"), "failed"),
        ],
    )
    async def test_the_outcome_of_a_handler_error(
        self, logs: Logs, error: Exception, outcome: str
    ) -> None:
        logs.start(LOG_LEVEL="debug")

        async def handler(_: Delivery) -> None:
            raise error

        await self.consume("t", handler)
        line = next(item for item in logs.lines() if item["msg"] == "finished")
        assert line["outcome"] == outcome
        assert line["trace"] == "t"


class TestSummary:
    def test_a_busy_consumer_says_how_it_did(self, logs: Logs) -> None:
        logs.start()
        tally = _Tally()
        tally.count("ok", False, 0.0)
        tally.count("ok", False, 0.0)
        tally.count("retry", False, 0.0)
        tally.count("retry", True, 0.0)
        tally.count("failed", False, 0.0)
        tally.report("enricher-msg", force=True)
        (line,) = logs.lines()
        check_line(line)
        assert line["msg"] == "messages handled"
        assert (line["consumer"], line["ok"], line["retried"], line["failed"]) == (
            "enricher-msg",
            2,
            1,
            2,
        )
        assert isinstance(line["avg_ms"], int)

    def test_an_idle_consumer_says_nothing(self, logs: Logs) -> None:
        logs.start()
        _Tally().report("c", force=True)
        assert logs.lines() == []

    def test_it_is_said_once_a_minute_and_the_count_starts_again(
        self, logs: Logs, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        logs.start()
        tally = _Tally()
        tally.count("ok", False, 0.0)
        tally.report("c")
        assert logs.lines() == []
        monkeypatch.setattr(bus_module, "SUMMARY_EVERY", 0.0)
        tally.report("c")
        tally.report("c")
        assert len(logs.lines()) == 1
        assert logs.lines()[0]["ok"] == 1


class TestHttp:
    @respx.mock
    async def test_a_request_carries_the_current_trace(self) -> None:
        route = respx.get("http://control:8080/v1/chats").mock(
            return_value=httpx.Response(200, json=[CHAT_VIEW])
        )
        client = ControlApiClient.create("http://control:8080", SecretStr("tok"))
        with trace_id.scope("http-trace"):
            await client.list_chats()
        assert route.calls.last.request.headers["x-homedeck-trace"] == "http-trace"
        await client.aclose()

    @respx.mock
    async def test_without_one_the_request_starts_a_trace(self) -> None:
        route = respx.get("http://control:8080/v1/chats").mock(
            return_value=httpx.Response(200, json=[])
        )
        client = ControlApiClient.create("http://control:8080", SecretStr("tok"))
        await client.list_chats()
        sent = route.calls.last.request.headers["x-homedeck-trace"]
        assert trace_id.accept(sent) == sent
        await client.aclose()

    @respx.mock
    async def test_a_body_is_not_what_the_header_is_for(self) -> None:
        route = respx.post("http://control:8080/v1/chats").mock(
            return_value=httpx.Response(200, json=CHAT_VIEW)
        )
        client = ControlApiClient.create("http://control:8080", SecretStr("tok"))
        with trace_id.scope("t"):
            await client.add_chat(AddChat(reference="@example_chat"))
        assert route.calls.last.request.headers["x-homedeck-trace"] == "t"
        await client.aclose()
