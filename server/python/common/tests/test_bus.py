# pyright: reportPrivateUsage=false, reportPrivateImportUsage=false
"""The delivery rules of `bus.py`, driven with fake messages and a fake JetStream."""

import asyncio
import json
from types import SimpleNamespace
from typing import Any, cast

import nats
import pytest
from common_helpers import NOW, FakeBus, FakeNatsMsg, RecordingSink, captured_logs, envelope_bytes
from nats.errors import Error as NatsError
from nats.errors import NoRespondersError, NoServersError
from nats.js.api import AckPolicy
from nats.js.errors import NotFoundError
from pydantic import BaseModel

from homedeck_common import bus as bus_module
from homedeck_common import subjects
from homedeck_common.bus import (
    Bus,
    ConsumerSpec,
    Delivery,
    HandlerFatal,
    HandlerRetry,
    _process,
    backoff_for,
    run_consumer,
)
from homedeck_common.errors import BusError, RequestError
from homedeck_common.events import Alert, AlertLevel, DigestEvent, DigestStatus, Heartbeat
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import NatsEnv


def digest_payload() -> dict[str, Any]:
    return {
        "digest_id": 1,
        "status": "draft",
        "target": "@c",
        "period_from": "2026-12-20T15:04:05Z",
        "period_to": "2026-12-20T15:04:05Z",
    }


class TestBackoff:
    @pytest.mark.parametrize(
        ("attempt", "seconds"),
        [(0, 10.0), (1, 10.0), (2, 60.0), (3, 300.0), (4, 1800.0), (5, 1800.0), (99, 1800.0)],
    )
    def test_grows_with_the_attempt_and_stops_at_the_last_step(
        self, attempt: int, seconds: float
    ) -> None:
        assert backoff_for(attempt) == seconds


class TestProcess:
    async def run(
        self, handler: Any, delivered: int = 1, msg: FakeNatsMsg | None = None
    ) -> tuple[FakeNatsMsg, FakeBus, RecordingSink]:
        msg = msg or FakeNatsMsg(envelope_bytes(digest_payload()), delivered=delivered)
        bus, sink = FakeBus(), RecordingSink()
        await _process(bus, "DIGEST", msg, handler, sink)  # pyright: ignore[reportArgumentType]
        return msg, bus, sink

    async def test_success_acks_once_and_only_after_the_handler_returned(self) -> None:
        journal: list[str] = []

        async def handler(delivery: Delivery) -> None:
            journal.append("handler-start")
            await asyncio.sleep(0)
            journal.append("handler-end")

        msg = FakeNatsMsg(journal=journal)
        await self.run(handler, msg=msg)
        assert journal == ["handler-start", "handler-end", "ack"]
        assert msg.names == ["ack"]

    async def test_a_handler_that_has_not_finished_means_no_ack_yet(self) -> None:
        gate = asyncio.Event()

        async def handler(delivery: Delivery) -> None:
            await gate.wait()

        msg = FakeNatsMsg()
        task = asyncio.create_task(self.run(handler, msg=msg))
        await asyncio.sleep(0.01)
        assert msg.calls == []
        gate.set()
        await task
        assert msg.names == ["ack"]

    @pytest.mark.parametrize(("attempt", "delay"), [(1, 10.0), (2, 60.0), (3, 300.0), (4, 1800.0)])
    async def test_retry_naks_with_the_delay_of_the_attempt(
        self, attempt: int, delay: float
    ) -> None:
        async def handler(delivery: Delivery) -> None:
            raise HandlerRetry("database restarting")

        msg, bus, sink = await self.run(handler, delivered=attempt)
        assert msg.calls == [("nak", delay)]
        assert sink.records == []
        assert bus.alerts == []

    async def test_the_fifth_failure_goes_to_the_failed_sink_with_an_alert_and_a_term(self) -> None:
        async def handler(delivery: Delivery) -> None:
            raise HandlerRetry("still down")

        msg, bus, sink = await self.run(handler, delivered=subjects.MAX_DELIVER)
        assert msg.names == ["term"]
        assert sink.records == [("DIGEST", "digest.draft", msg.data, "still down", 5)]
        assert len(bus.alerts) == 1
        level, code, message, details = bus.alerts[0]
        assert (level, code) == (AlertLevel.WARNING, "job_failed")
        assert "digest.draft" in message
        assert "5 times" in message
        assert details == {"stream": "DIGEST", "subject": "digest.draft", "attempts": 5}

    async def test_a_fatal_failure_does_not_wait_for_the_fifth_attempt(self) -> None:
        async def handler(delivery: Delivery) -> None:
            raise HandlerFatal("payload does not parse")

        msg, bus, sink = await self.run(handler, delivered=1)
        assert msg.names == ["term"]
        assert sink.records[0][3:] == ("payload does not parse", 1)
        assert bus.alerts[0][1] == "job_failed"

    async def test_an_unexpected_exception_is_retried_and_its_text_is_not_kept(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        async def handler(delivery: Delivery) -> None:
            raise ValueError("message text SECRET")

        with captured_logs(monkeypatch, bus_module):
            msg, _, sink = await self.run(handler, delivered=1)
        assert msg.calls == [("nak", 10.0)]
        assert sink.records == []

    async def test_an_unexpected_exception_on_the_last_attempt_records_only_its_type(self) -> None:
        async def handler(delivery: Delivery) -> None:
            raise ValueError("message text SECRET")

        msg, _, sink = await self.run(handler, delivered=5)
        assert sink.records[0][3] == "unexpected ValueError"
        assert "SECRET" not in sink.records[0][3]
        assert msg.names == ["term"]

    async def test_cancellation_propagates_and_leaves_the_message_unacknowledged(self) -> None:
        async def handler(delivery: Delivery) -> None:
            raise asyncio.CancelledError

        msg = FakeNatsMsg()
        with pytest.raises(asyncio.CancelledError):
            await self.run(handler, msg=msg)
        assert msg.calls == []

    async def test_a_broken_failed_sink_does_not_stop_the_alert_or_the_term(self) -> None:
        async def handler(delivery: Delivery) -> None:
            raise HandlerFatal("x")

        bus, sink, msg = FakeBus(), RecordingSink(), FakeNatsMsg()
        sink.error = RuntimeError("db down")
        await _process(bus, "S", msg, handler, sink)  # pyright: ignore[reportArgumentType]
        assert len(bus.alerts) == 1
        assert msg.names == ["term"]

    async def test_a_failing_alert_does_not_stop_the_term(self) -> None:
        async def handler(delivery: Delivery) -> None:
            raise HandlerFatal("x")

        bus, sink, msg = FakeBus(), RecordingSink(), FakeNatsMsg()
        bus.alert_error = BusError("nats down")
        await _process(bus, "S", msg, handler, sink)  # pyright: ignore[reportArgumentType]
        assert len(sink.records) == 1
        assert msg.names == ["term"]

    async def test_a_failed_ack_is_swallowed_so_the_message_comes_again(self) -> None:
        async def handler(delivery: Delivery) -> None:
            return None

        msg = FakeNatsMsg()
        msg.fail_on["ack"] = NatsError()
        await self.run(handler, msg=msg)
        assert msg.names == ["ack"]

    async def test_the_attempt_defaults_to_one_without_metadata(self) -> None:
        seen: list[int] = []

        async def handler(delivery: Delivery) -> None:
            seen.append(delivery.attempt)

        msg = FakeNatsMsg()
        msg.metadata = SimpleNamespace()  # pyright: ignore[reportAttributeAccessIssue]
        await self.run(handler, msg=msg)
        assert seen == [1]


class TestDelivery:
    def test_a_valid_envelope_decodes(self) -> None:
        delivery = Delivery(FakeNatsMsg(envelope_bytes(digest_payload())), 2)  # pyright: ignore[reportArgumentType]
        envelope = delivery.envelope(DigestEvent)
        assert envelope.payload.status is DigestStatus.DRAFT
        assert (delivery.attempt, delivery.subject) == (2, "digest.draft")

    def test_an_invalid_payload_is_fatal_and_the_error_holds_no_content(self) -> None:
        payload = {**digest_payload(), "digest_id": "SECRET MESSAGE TEXT"}
        delivery = Delivery(FakeNatsMsg(envelope_bytes(payload)), 1)  # pyright: ignore[reportArgumentType]
        with pytest.raises(HandlerFatal) as raised:
            delivery.envelope(DigestEvent)
        assert "digest_id" in str(raised.value)
        assert "SECRET" not in str(raised.value)

    async def test_in_progress_swallows_a_nats_error(self) -> None:
        msg = FakeNatsMsg()
        msg.fail_on["in_progress"] = NatsError()
        await Delivery(msg, 1).in_progress()  # pyright: ignore[reportArgumentType]
        assert msg.names == ["in_progress"]

    async def test_ack_nak_term_pass_through(self) -> None:
        msg = FakeNatsMsg()
        delivery = Delivery(msg, 1)  # pyright: ignore[reportArgumentType]
        await delivery.ack()
        await delivery.nak(3.0)
        await delivery.term()
        assert msg.calls == [("ack", None), ("nak", 3.0), ("term", None)]


class TestConsumerSpec:
    def test_builder(self) -> None:
        spec = ConsumerSpec.new("MSG", "d", "a.>", "b.>")
        assert spec.filter_subjects == ("a.>", "b.>")
        assert (spec.concurrency, spec.ack_wait) == (1, subjects.ACK_WAIT)
        assert spec.with_concurrency(0).concurrency == 1
        assert spec.with_concurrency(4).concurrency == 4
        assert spec.with_ack_wait(9.0).ack_wait == 9.0
        assert spec.concurrency == 1


class FakeSub:
    def __init__(self, messages: list[Any], stop: asyncio.Event) -> None:
        self.pending = list(messages)
        self.stop = stop
        self.script: list[Exception] = []
        self.fetch_sizes: list[int] = []
        self.unsubscribed = False

    async def fetch(self, batch: int, timeout: float) -> list[Any]:  # noqa: ASYNC109
        self.fetch_sizes.append(batch)
        if self.script:
            raise self.script.pop(0)
        if self.pending:
            taken, self.pending = self.pending[:batch], self.pending[batch:]
            return taken
        self.stop.set()
        await asyncio.sleep(0)
        raise TimeoutError

    async def unsubscribe(self) -> None:
        self.unsubscribed = True


class FakeJS:
    def __init__(self, sub: FakeSub, exists: bool = True) -> None:
        self.sub = sub
        self.exists = exists
        self.added: list[Any] = []
        self.info_error: Exception | None = None

    async def consumer_info(self, stream: str, durable: str) -> Any:
        if self.info_error is not None:
            raise self.info_error
        if not self.exists:
            raise NotFoundError()
        return SimpleNamespace()

    async def add_consumer(self, stream: str, config: Any) -> None:
        self.added.append((stream, config))

    async def pull_subscribe_bind(self, durable: str, stream: str) -> FakeSub:
        return self.sub


class TestRunConsumer:
    def setup_method(self) -> None:
        self.stop = asyncio.Event()

    def make(
        self, count: int, exists: bool = True
    ) -> tuple[FakeBus, FakeSub, FakeJS, list[FakeNatsMsg]]:
        msgs = [FakeNatsMsg(envelope_bytes(digest_payload()), delivered=1) for _ in range(count)]
        sub = FakeSub(msgs, self.stop)
        js = FakeJS(sub, exists)
        return FakeBus(js), sub, js, msgs

    async def test_every_message_is_handled_then_acked_and_the_subscription_closed(self) -> None:
        bus, sub, _, msgs = self.make(3)
        handled: list[str] = []

        async def handler(delivery: Delivery) -> None:
            handled.append(delivery.subject)

        await run_consumer(
            cast("Bus", bus),
            ConsumerSpec.new("DIGEST", "d", "digest.>"),
            handler,
            RecordingSink(),
            self.stop,
        )
        assert len(handled) == 3
        assert all(m.names == ["ack"] for m in msgs)
        assert sub.unsubscribed

    async def test_it_never_holds_more_messages_than_its_concurrency(self) -> None:
        bus, sub, _, _ = self.make(6)
        active = peak = 0

        async def handler(delivery: Delivery) -> None:
            nonlocal active, peak
            active += 1
            peak = max(peak, active)
            await asyncio.sleep(0.02)
            active -= 1

        spec = ConsumerSpec.new("DIGEST", "d", "digest.>").with_concurrency(2)
        await run_consumer(cast("Bus", bus), spec, handler, RecordingSink(), self.stop)
        assert peak == 2
        assert max(sub.fetch_sizes) <= 2

    async def test_a_failing_message_never_ends_the_loop(self) -> None:
        bus, _, _, msgs = self.make(2)
        calls = 0

        async def handler(delivery: Delivery) -> None:
            nonlocal calls
            calls += 1
            if calls == 1:
                raise HandlerRetry("later")

        await run_consumer(
            cast("Bus", bus),
            ConsumerSpec.new("DIGEST", "d", "digest.>"),
            handler,
            RecordingSink(),
            self.stop,
        )
        assert msgs[0].calls == [("nak", 10.0)]
        assert msgs[1].names == ["ack"]

    async def test_the_consumer_is_created_when_missing_with_the_delivery_policy(self) -> None:
        bus, _, js, _ = self.make(0, exists=False)

        async def handler(delivery: Delivery) -> None:
            return None

        spec = ConsumerSpec.new("MSG", "enricher-msg", "msg.ingested.>").with_ack_wait(42.0)
        await run_consumer(cast("Bus", bus), spec, handler, RecordingSink(), self.stop)
        stream, config = js.added[0]
        assert stream == "MSG"
        assert config.durable_name == "enricher-msg"
        assert config.ack_policy == AckPolicy.EXPLICIT
        assert config.max_deliver == 5
        assert config.ack_wait == 42.0
        assert config.filter_subject == "msg.ingested.>"
        assert not config.filter_subjects

    async def test_several_filters_use_filter_subjects(self) -> None:
        bus, _, js, _ = self.make(0, exists=False)

        async def handler(delivery: Delivery) -> None:
            return None

        spec = ConsumerSpec.new("DIGEST", "bot-digest", "digest.draft", "digest.approved")
        await run_consumer(cast("Bus", bus), spec, handler, RecordingSink(), self.stop)
        config = js.added[0][1]
        assert config.filter_subjects == ["digest.draft", "digest.approved"]
        assert not config.filter_subject

    async def test_an_existing_consumer_is_left_alone(self) -> None:
        bus, _, js, _ = self.make(0, exists=True)

        async def handler(delivery: Delivery) -> None:
            return None

        await run_consumer(
            cast("Bus", bus), ConsumerSpec.new("S", "d", "s.>"), handler, RecordingSink(), self.stop
        )
        assert js.added == []

    async def test_a_lookup_failure_is_a_bus_error(self) -> None:
        bus, _, js, _ = self.make(0)
        js.info_error = NatsError()

        async def handler(delivery: Delivery) -> None:
            return None

        with pytest.raises(BusError):
            await run_consumer(
                cast("Bus", bus),
                ConsumerSpec.new("S", "d", "s.>"),
                handler,
                RecordingSink(),
                self.stop,
            )

    async def test_a_fetch_error_on_a_live_connection_is_survived(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        bus, sub, _, msgs = self.make(1)
        sub.script = [NatsError()]

        async def quick(stop: asyncio.Event, seconds: float) -> bool:
            return False

        monkeypatch.setattr(bus_module, "sleep_or_stop", quick)

        async def handler(delivery: Delivery) -> None:
            return None

        await run_consumer(
            cast("Bus", bus), ConsumerSpec.new("S", "d", "s.>"), handler, RecordingSink(), self.stop
        )
        assert msgs[0].names == ["ack"]

    async def test_a_fetch_error_on_a_dead_connection_raises(self) -> None:
        bus, sub, _, _ = self.make(1)
        bus.is_connected = False
        sub.script = [NatsError()]

        async def handler(delivery: Delivery) -> None:
            return None

        with pytest.raises(BusError):
            await run_consumer(
                cast("Bus", bus),
                ConsumerSpec.new("S", "d", "s.>"),
                handler,
                RecordingSink(),
                self.stop,
            )
        assert sub.unsubscribed

    async def test_messages_in_hand_finish_after_stop(self) -> None:
        bus, _, _, msgs = self.make(1)
        started = asyncio.Event()

        async def handler(delivery: Delivery) -> None:
            started.set()
            self.stop.set()
            await asyncio.sleep(0.03)

        await run_consumer(
            cast("Bus", bus), ConsumerSpec.new("S", "d", "s.>"), handler, RecordingSink(), self.stop
        )
        assert msgs[0].names == ["ack"]


class FakeJetStreamForBus:
    def __init__(self) -> None:
        self.published: list[tuple[str, bytes, dict[str, str] | None]] = []
        self.error: Exception | None = None
        self.duplicate = False

    async def publish(
        self,
        subject: str,
        payload: bytes,
        timeout: float | None = None,  # noqa: ASYNC109
        headers: dict[str, str] | None = None,
    ) -> Any:
        if self.error is not None:
            raise self.error
        self.published.append((subject, payload, headers))
        return SimpleNamespace(duplicate=self.duplicate)


class FakeClient:
    def __init__(self) -> None:
        self.js = FakeJetStreamForBus()
        self.core: list[tuple[str, bytes]] = []
        self.is_connected = True
        self.reply: Any = SimpleNamespace(data=b"{}")
        self.request_error: Exception | None = None
        self.drained = False
        self.drain_error: Exception | None = None

    def jetstream(self) -> FakeJetStreamForBus:
        return self.js

    async def publish(self, subject: str, data: bytes) -> None:
        self.core.append((subject, data))

    async def request(self, subject: str, data: bytes, timeout: float) -> Any:  # noqa: ASYNC109
        if self.request_error is not None:
            raise self.request_error
        return self.reply

    async def drain(self) -> None:
        if self.drain_error is not None:
            raise self.drain_error
        self.drained = True


class TestBus:
    def make(self) -> tuple[Bus, FakeClient]:
        client = FakeClient()
        return Bus(client, "svc"), client  # pyright: ignore[reportArgumentType]

    async def test_publish_sends_the_envelope_id_as_nats_msg_id(self) -> None:
        bus, client = self.make()
        envelope = bus_module.Envelope[Alert].new(
            "digest.draft", "svc", Alert(level=AlertLevel.INFO, code="c", service="s", message="m")
        )
        await bus.publish("digest.draft", envelope)
        subject, payload, headers = client.js.published[0]
        assert subject == "digest.draft"
        assert headers is not None
        assert headers["Nats-Msg-Id"] == envelope.id
        assert set(headers) == {"Nats-Msg-Id", "Homedeck-Trace"}
        assert json.loads(payload)["id"] == envelope.id

    async def test_a_server_side_duplicate_is_not_an_error(self) -> None:
        bus, client = self.make()
        client.js.duplicate = True
        await bus.emit("x.y", "x.y", Heartbeat(service="a", at=NOW, version="v"))
        assert len(client.js.published) == 1

    async def test_publish_failure_is_a_bus_error_without_details(self) -> None:
        bus, client = self.make()
        client.js.error = TimeoutError()
        with pytest.raises(BusError) as raised:
            await bus.emit("x.y", "x.y", Heartbeat(service="a", at=NOW, version="v"))
        assert "x.y" in str(raised.value)

    async def test_emit_wraps_in_a_fresh_envelope_from_this_service(self) -> None:
        bus, client = self.make()
        await bus.emit("a.b", "a.b", Heartbeat(service="a", at=NOW, version="v"))
        await bus.emit("a.b", "a.b", Heartbeat(service="a", at=NOW, version="v"))
        first, second = (json.loads(p[1]) for p in client.js.published)
        assert first["source"] == "svc"
        assert first["type"] == "a.b"
        assert first["v"] == 1
        assert first["id"] != second["id"]

    async def test_alert_goes_to_the_level_subject_with_the_subject_as_type(self) -> None:
        bus, client = self.make()
        await bus.alert(AlertLevel.CRITICAL, "disk_high", "disk is full", {"free": 1})
        subject, payload, _ = client.js.published[0]
        wire = json.loads(payload)
        assert subject == "evt.alert.critical"
        assert wire["type"] == "evt.alert.critical"
        assert wire["payload"] == {
            "level": "critical",
            "code": "disk_high",
            "service": "svc",
            "message": "disk is full",
            "details": {"free": 1},
        }

    async def test_publish_core_sends_json_without_a_stream(self) -> None:
        bus, client = self.make()
        await bus.publish_core("evt.heartbeat.svc", Heartbeat(service="svc", at=NOW, version="v"))
        subject, data = client.core[0]
        assert subject == "evt.heartbeat.svc"
        assert json.loads(data)["service"] == "svc"

    async def test_publish_core_failure_is_a_bus_error(self) -> None:
        bus, client = self.make()

        async def broken(subject: str, data: bytes) -> None:
            raise OSError

        client.publish = broken  # pyright: ignore[reportAttributeAccessIssue]
        with pytest.raises(BusError):
            await bus.publish_core("a", Heartbeat(service="s", at=NOW, version="v"))

    async def test_request_parses_the_reply(self) -> None:
        bus, client = self.make()
        client.reply = SimpleNamespace(
            data=json.dumps({"model": "m", "dim": 1, "vectors": [[0.5]]}).encode()
        )
        reply = await bus.request("rpc.embed", bus_module_request(), bus_module_reply(), 1.0)
        assert reply.vectors == [[0.5]]
        assert reply.error is None

    async def test_request_timeout_nobody_listening_and_garbage(self) -> None:
        bus, client = self.make()
        for error, text in (
            (TimeoutError(), "no reply"),
            (NoRespondersError(), "nobody"),
            (NatsError(), "Error"),
        ):
            client.request_error = error
            with pytest.raises(RequestError) as raised:
                await bus.request("rpc.embed", bus_module_request(), bus_module_reply(), 1.0)
            assert text in str(raised.value)
        client.request_error = None
        client.reply = SimpleNamespace(data=b'{"nope": 1}')
        with pytest.raises(RequestError, match="unreadable"):
            await bus.request("rpc.embed", bus_module_request(), bus_module_reply(), 1.0)

    async def test_close_drains_and_survives_a_drain_error(self) -> None:
        bus, client = self.make()
        await bus.close()
        assert client.drained
        client.drain_error = NatsError()
        await bus.close()

    def test_properties(self) -> None:
        bus, client = self.make()
        assert bus.client is client
        assert bus.source == "svc"
        assert bus.is_connected
        assert bus.jetstream is client.js


def bus_module_request() -> BaseModel:
    from homedeck_common.events import EmbedRequest

    return EmbedRequest(texts=["a"])


def bus_module_reply() -> Any:
    from homedeck_common.events import EmbedReply

    return EmbedReply


class TestConnect:
    ENV = NatsEnv("nats://n:4222", "svc", SecretStr("pw"))

    async def test_it_retries_the_first_connection_and_passes_credentials(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        attempts: list[dict[str, Any]] = []
        client = FakeClient()

        async def connect(**kwargs: Any) -> FakeClient:
            attempts.append(kwargs)
            if len(attempts) < 3:
                raise NoServersError
            return client

        async def never_stopped(stop: asyncio.Event, seconds: float) -> bool:
            return False

        monkeypatch.setattr(nats, "connect", connect)
        monkeypatch.setattr(bus_module, "sleep_or_stop", never_stopped)
        bus = await Bus.connect(self.ENV, "bot", asyncio.Event())
        assert len(attempts) == 3
        assert bus.source == "bot"
        last = attempts[-1]
        assert last["servers"] == ["nats://n:4222"]
        assert (last["user"], last["password"], last["name"]) == ("svc", "pw", "bot")
        assert last["max_reconnect_attempts"] == -1

    async def test_no_credentials_means_none(self, monkeypatch: pytest.MonkeyPatch) -> None:
        seen: dict[str, Any] = {}

        async def connect(**kwargs: Any) -> FakeClient:
            seen.update(kwargs)
            return FakeClient()

        monkeypatch.setattr(nats, "connect", connect)
        await Bus.connect(NatsEnv("nats://n", None, None), "bot")
        assert seen["user"] is None
        assert seen["password"] is None

    async def test_stopping_while_waiting_gives_up(self, monkeypatch: pytest.MonkeyPatch) -> None:
        async def connect(**kwargs: Any) -> FakeClient:
            raise OSError

        async def stopped(stop: asyncio.Event, seconds: float) -> bool:
            return True

        monkeypatch.setattr(nats, "connect", connect)
        monkeypatch.setattr(bus_module, "sleep_or_stop", stopped)
        with pytest.raises(BusError, match="stopped"):
            await Bus.connect(self.ENV, "bot", asyncio.Event())

    async def test_without_a_stop_event_it_sleeps_and_retries(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        calls = 0
        slept: list[float] = []

        async def connect(**kwargs: Any) -> FakeClient:
            nonlocal calls
            calls += 1
            if calls == 1:
                raise TimeoutError
            return FakeClient()

        async def fake_sleep(seconds: float) -> None:
            slept.append(seconds)

        monkeypatch.setattr(nats, "connect", connect)
        monkeypatch.setattr(bus_module.asyncio, "sleep", fake_sleep)
        await Bus.connect(self.ENV, "bot")
        assert slept == [1.0]
