"""NATS JetStream: publishing with idempotency keys, request-reply, and the durable consumer
loop every worker runs (`bus.rs`).

The consumer loop holds the delivery rules in one place:

- a message is acknowledged only after its handler finished writing (ack after write);
- a retryable failure is NAKed with a growing delay from `subjects.BACKOFF`;
- the fifth failure, or a failure the handler calls fatal, goes to `failed_jobs` through the
  failed-job sink, raises `evt.alert.warning`, and is terminated;
- on shutdown the loop finishes the messages in hand and stops taking new ones.
"""

import asyncio
import contextlib
import time
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass, field, replace
from typing import Any, Protocol

import nats
from nats.aio.client import Client as NatsClient
from nats.aio.msg import Msg
from nats.errors import Error as NatsError
from nats.errors import NoRespondersError
from nats.js import JetStreamContext
from nats.js.api import AckPolicy, ConsumerConfig
from nats.js.errors import NotFoundError
from pydantic import BaseModel, TypeAdapter, ValidationError

from homedeck_common import subjects
from homedeck_common.errors import BusError, RequestError
from homedeck_common.events import Alert, AlertLevel, Envelope, decode_envelope
from homedeck_common.logging import get_logger, process, trace_id
from homedeck_common.settings import NatsEnv
from homedeck_common.shutdown import GRACE, sleep_or_stop

log = get_logger(__name__)

CONNECT_TIMEOUT = 10.0
PUBLISH_ACK_TIMEOUT = 10.0
FETCH_TIMEOUT = 2.0
MAX_CONNECT_DELAY = 15.0
SUMMARY_EVERY = 60.0


class Bus:
    def __init__(self, client: NatsClient, source: str) -> None:
        self._client = client
        self._js: JetStreamContext = client.jetstream()  # pyright: ignore[reportUnknownMemberType]
        self._source = source

    @classmethod
    async def connect(
        cls, nats_env: NatsEnv, service: str, stop: asyncio.Event | None = None
    ) -> "Bus":
        """Connects, retrying the first connection: at boot NATS may come up after the
        service. Gives up only when `stop` is set."""
        delay = 1.0
        while True:
            try:
                client = await nats.connect(  # pyright: ignore[reportUnknownMemberType]
                    servers=[nats_env.url],
                    name=service,
                    user=nats_env.user,
                    password=nats_env.password.expose() if nats_env.password else None,
                    connect_timeout=CONNECT_TIMEOUT,
                    allow_reconnect=True,
                    max_reconnect_attempts=-1,
                    reconnect_time_wait=2,
                    error_cb=_on_error,
                    disconnected_cb=_on_disconnected,
                    reconnected_cb=_on_reconnected,
                )
            except (NatsError, OSError, TimeoutError) as error:
                log.warning(
                    "NATS not reachable yet", error_type=type(error).__name__, retry_in_s=delay
                )
                if stop is not None and await sleep_or_stop(stop, delay):
                    raise BusError("stopped while connecting to NATS") from error
                if stop is None:
                    await asyncio.sleep(delay)
                delay = min(delay * 2, MAX_CONNECT_DELAY)
                continue
            log.info("connected to NATS", url=nats_env.url)
            return cls(client, service)

    @property
    def client(self) -> NatsClient:
        return self._client

    @property
    def jetstream(self) -> JetStreamContext:
        return self._js

    @property
    def source(self) -> str:
        return self._source

    @property
    def is_connected(self) -> bool:
        return self._client.is_connected

    async def close(self) -> None:
        try:
            await self._client.drain()
        except (NatsError, OSError, TimeoutError) as error:
            log.warning("NATS drain failed", error_type=type(error).__name__)

    async def publish(self, subject: str, envelope: Envelope[Any]) -> None:
        """Publishes an envelope to a stream and waits for the server's acknowledgement. The
        envelope's id goes in `Nats-Msg-Id`, so a second publish of the same event inside the
        duplicate window is dropped by the server; the current trace goes in `Homedeck-Trace`."""
        async with process("bus.publish", level="debug", subject=subject, event_id=envelope.id):
            try:
                ack = await self._js.publish(
                    subject,
                    envelope.encode(),
                    timeout=PUBLISH_ACK_TIMEOUT,
                    headers={
                        "Nats-Msg-Id": envelope.id,
                        trace_id.EVENT_HEADER: trace_id.current_or_new(),
                    },
                )
            except (NatsError, TimeoutError) as error:
                raise BusError(f"publish to {subject} failed: {type(error).__name__}") from error
            if ack.duplicate:
                log.debug(
                    "duplicate publish dropped by the server", subject=subject, id=envelope.id
                )

    async def emit(self, subject: str, kind: str, payload: BaseModel) -> None:
        await self.publish(subject, Envelope[Any].new(kind, self._source, payload))

    async def publish_core(self, subject: str, payload: BaseModel) -> None:
        """Core NATS, no stream: status and heartbeats nobody needs to replay."""
        try:
            await self._client.publish(subject, payload.model_dump_json(by_alias=True).encode())
        except (NatsError, OSError) as error:
            raise BusError(f"publish to {subject} failed: {type(error).__name__}") from error

    async def request[Rep](
        self,
        subject: str,
        request: BaseModel,
        reply_type: type[Rep] | TypeAdapter[Rep],
        timeout: float,  # noqa: ASYNC109
    ) -> Rep:
        try:
            reply = await self._client.request(
                subject, request.model_dump_json(by_alias=True).encode(), timeout=timeout
            )
        except TimeoutError as error:
            raise RequestError(subject, f"no reply within {timeout:g} s") from error
        except NoRespondersError as error:
            raise RequestError(subject, "nobody is listening") from error
        except (NatsError, OSError) as error:
            raise RequestError(subject, type(error).__name__) from error
        adapter = reply_type if isinstance(reply_type, TypeAdapter) else TypeAdapter(reply_type)
        try:
            return adapter.validate_json(reply.data)
        except ValidationError as error:
            raise RequestError(
                subject, f"unreadable reply: {describe_validation(error)}"
            ) from error

    async def alert(
        self,
        level: AlertLevel,
        code: str,
        message: str,
        details: Any = None,
    ) -> None:
        """Raises an alert for the bot (`evt.alert.<level>`)."""
        alert = Alert(
            level=level, code=code, service=self._source, message=message, details=details
        )
        subject = subjects.alert(level.value)
        await self.emit(subject, subject, alert)


async def _on_error(error: Exception) -> None:
    log.warning("NATS error", error_type=type(error).__name__)


async def _on_disconnected() -> None:
    log.warning("NATS disconnected")


async def _on_reconnected() -> None:
    log.info("NATS reconnected")


def describe_validation(error: ValidationError) -> str:
    """Where a payload is wrong, never what it held (a payload may carry message text)."""
    return "; ".join(
        f"{'.'.join(str(part) for part in item['loc'])}: {item['type']}" for item in error.errors()
    )


class HandlerError(Exception):
    pass


class HandlerRetry(HandlerError):  # noqa: N818
    """Try again later (a database that is restarting, a model that timed out)."""

    log_outcome = "retry"


class HandlerFatal(HandlerError):  # noqa: N818
    """Will never succeed (a payload that does not parse, a file that is gone)."""

    log_outcome = "failed"


class Delivery:
    """One delivered message."""

    __slots__ = ("_msg", "attempt", "payload", "subject")

    def __init__(self, msg: Msg, attempt: int) -> None:
        self._msg = msg
        self.subject: str = msg.subject
        self.payload: bytes = msg.data
        self.attempt = attempt

    def envelope[T](self, payload_type: type[T] | TypeAdapter[T]) -> Envelope[T]:
        """The payload as an envelope; a payload that does not parse is fatal."""
        try:
            return decode_envelope(self.payload, payload_type)
        except ValidationError as error:
            raise HandlerFatal(f"payload does not parse: {describe_validation(error)}") from error

    async def in_progress(self) -> None:
        """Tells the server the handler is still working, restarting the ack-wait clock."""
        try:
            await self._msg.in_progress()
        except (NatsError, OSError) as error:
            log.warning(
                "could not extend the ack wait",
                subject=self.subject,
                error_type=type(error).__name__,
            )

    async def ack(self) -> None:
        await self._msg.ack()

    async def nak(self, delay: float | None = None) -> None:
        await self._msg.nak(delay=delay)

    async def term(self) -> None:
        await self._msg.term()


Handler = Callable[[Delivery], Awaitable[None]]


class FailedJobSink(Protocol):
    async def record(
        self, stream: str, subject: str, payload: bytes, error: str, attempts: int
    ) -> None: ...


@dataclass(frozen=True, slots=True)
class ConsumerSpec:
    stream: str
    durable: str
    filter_subjects: tuple[str, ...]
    concurrency: int = 1
    ack_wait: float = subjects.ACK_WAIT

    @classmethod
    def new(cls, stream: str, durable: str, *filters: str) -> "ConsumerSpec":
        return cls(stream=stream, durable=durable, filter_subjects=tuple(filters))

    def with_concurrency(self, concurrency: int) -> "ConsumerSpec":
        return replace(self, concurrency=max(1, concurrency))

    def with_ack_wait(self, ack_wait: float) -> "ConsumerSpec":
        return replace(self, ack_wait=ack_wait)


def backoff_for(attempt: int) -> float:
    index = max(attempt - 1, 0)
    return subjects.BACKOFF[min(index, len(subjects.BACKOFF) - 1)]


async def _bind(bus: Bus, spec: ConsumerSpec) -> JetStreamContext.PullSubscription:
    js = bus.jetstream
    try:
        await js.consumer_info(spec.stream, spec.durable)
    except NotFoundError:
        filters = list(spec.filter_subjects)
        config = ConsumerConfig(
            durable_name=spec.durable,
            ack_policy=AckPolicy.EXPLICIT,
            ack_wait=spec.ack_wait,
            max_deliver=subjects.MAX_DELIVER,
            filter_subject=filters[0] if len(filters) == 1 else None,
            filter_subjects=filters if len(filters) > 1 else None,
        )
        try:
            await js.add_consumer(spec.stream, config=config)  # pyright: ignore[reportUnknownMemberType]
        except (NatsError, OSError, TimeoutError) as error:
            raise BusError(
                f"could not create consumer {spec.durable}: {type(error).__name__}"
            ) from error
    except (NatsError, OSError, TimeoutError) as error:
        raise BusError(
            f"could not look up consumer {spec.durable}: {type(error).__name__}"
        ) from error
    return await js.pull_subscribe_bind(spec.durable, spec.stream)


@dataclass(slots=True)
class _Tally:
    """What a consumer got through since it last said so."""

    ok: int = 0
    retried: int = 0
    failed: int = 0
    busy_s: float = 0.0
    reported_at: float = field(default_factory=time.monotonic)

    def count(self, outcome: str, final_attempt: bool, started: float) -> None:
        if outcome == "ok":
            self.ok += 1
        elif outcome == "retry" and not final_attempt:
            self.retried += 1
        else:
            self.failed += 1
        self.busy_s += time.monotonic() - started

    def report(self, consumer: str, *, force: bool = False) -> None:
        now = time.monotonic()
        if not force and now - self.reported_at < SUMMARY_EVERY:
            return
        handled = self.ok + self.retried + self.failed
        if handled:
            log.info(
                "messages handled",
                consumer=consumer,
                ok=self.ok,
                retried=self.retried,
                failed=self.failed,
                avg_ms=int(self.busy_s * 1000 / handled),
            )
        self.ok = self.retried = self.failed = 0
        self.busy_s = 0.0
        self.reported_at = now


async def run_consumer(
    bus: Bus,
    spec: ConsumerSpec,
    handler: Handler,
    failed: FailedJobSink,
    stop: asyncio.Event,
) -> None:
    """Runs a consumer until `stop` is set. Raises only when the consumer itself cannot be
    created or the connection is gone; a failing message never ends the loop."""
    subscription = await _bind(bus, spec)
    log.info("consumer started", stream=spec.stream, consumer=spec.durable)
    inflight: set[asyncio.Task[None]] = set()
    tally = _Tally()
    try:
        while not stop.is_set():
            tally.report(spec.durable)
            inflight = {task for task in inflight if not task.done()}
            free = spec.concurrency - len(inflight)
            if free <= 0:
                await asyncio.wait(inflight, timeout=1.0, return_when=asyncio.FIRST_COMPLETED)
                continue
            try:
                batch = await subscription.fetch(free, timeout=FETCH_TIMEOUT)
            except TimeoutError:
                continue
            except NatsError as error:
                if not bus.is_connected:
                    raise BusError("connection to NATS is closed") from error
                log.warning("fetch failed", consumer=spec.durable, error_type=type(error).__name__)
                await sleep_or_stop(stop, 2.0)
                continue
            for msg in batch:
                task = asyncio.create_task(
                    _process(bus, spec.stream, msg, handler, failed, spec.durable, tally)
                )
                inflight.add(task)
    finally:
        if inflight:
            _, left = await asyncio.wait(inflight, timeout=GRACE)
            for task in left:
                task.cancel()
        with contextlib.suppress(NatsError, OSError):
            await subscription.unsubscribe()
        tally.report(spec.durable, force=True)
        log.info("consumer stopped", consumer=spec.durable)


def _attempt(msg: Msg) -> int:
    try:
        return int(msg.metadata.num_delivered)
    except (AttributeError, NatsError, ValueError):
        return 1


def _trace_of(msg: Msg) -> str:
    headers: Mapping[str, str] | None = getattr(msg, "headers", None)
    return trace_id.accept(None if headers is None else headers.get(trace_id.EVENT_HEADER))


async def _process(
    bus: Bus,
    stream: str,
    msg: Msg,
    handler: Handler,
    failed: FailedJobSink,
    consumer: str = "",
    tally: _Tally | None = None,
) -> None:
    """One message, under the trace its sender gave it."""
    with trace_id.scope(_trace_of(msg)):
        await _deliver(bus, stream, msg, handler, failed, consumer, tally)


async def _deliver(
    bus: Bus,
    stream: str,
    msg: Msg,
    handler: Handler,
    failed: FailedJobSink,
    consumer: str,
    tally: _Tally | None,
) -> None:
    attempt = _attempt(msg)
    delivery = Delivery(msg, attempt)
    retry_reason: str | None = None
    fatal_reason: str | None = None
    started = time.monotonic()
    outcome = "ok"
    try:
        async with process(
            "bus.handle",
            level="debug",
            consumer=consumer,
            subject=delivery.subject,
            attempt=attempt,
        ):
            await handler(delivery)
    except HandlerRetry as error:
        retry_reason, outcome = str(error), "retry"
    except HandlerFatal as error:
        fatal_reason, outcome = str(error), "failed"
    except asyncio.CancelledError:
        raise
    except Exception as error:
        log.exception("handler raised unexpectedly", subject=delivery.subject, attempt=attempt)
        retry_reason, outcome = f"unexpected {type(error).__name__}", "retry"
    if tally is not None:
        tally.count(outcome, attempt >= subjects.MAX_DELIVER, started)
    try:
        if retry_reason is None and fatal_reason is None:
            await delivery.ack()
        elif fatal_reason is None and retry_reason is not None and attempt < subjects.MAX_DELIVER:
            delay = backoff_for(attempt)
            log.warning(
                "retrying later",
                subject=delivery.subject,
                attempt=attempt,
                delay_s=delay,
                reason=retry_reason,
            )
            await delivery.nak(delay)
        else:
            reason = fatal_reason if fatal_reason is not None else (retry_reason or "failed")
            await _give_up(bus, stream, delivery, reason, failed)
    except (NatsError, OSError, TimeoutError) as error:
        log.warning(
            "acknowledgement failed; the message will come again",
            subject=delivery.subject,
            error_type=type(error).__name__,
        )


async def _give_up(
    bus: Bus, stream: str, delivery: Delivery, reason: str, failed: FailedJobSink
) -> None:
    log.error(
        "job failed for good", subject=delivery.subject, attempt=delivery.attempt, reason=reason
    )
    try:
        await failed.record(stream, delivery.subject, delivery.payload, reason, delivery.attempt)
    except Exception as error:
        log.error("could not record the failed job", error_type=type(error).__name__)  # noqa: TRY400
    try:
        await bus.alert(
            AlertLevel.WARNING,
            "job_failed",
            f"A job on {delivery.subject} failed {delivery.attempt} times and was set aside.",
            {"stream": stream, "subject": delivery.subject, "attempts": delivery.attempt},
        )
    except BusError as error:
        log.warning("could not raise the job_failed alert", error=str(error))
    await delivery.term()
