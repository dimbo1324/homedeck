import asyncio
from types import SimpleNamespace
from typing import Any

import numpy as np
from enricher_fakes import vector_for
from nats.errors import Error as NatsError

from homedeck_common import subjects
from homedeck_common.events import EmbedReply, EmbedRequest
from homedeck_enricher.rpc import EmbedResponder


class FakeSubscription:
    def __init__(self) -> None:
        self.drained = False

    async def drain(self) -> None:
        self.drained = True


class FakeClient:
    def __init__(self) -> None:
        self.subscription = FakeSubscription()
        self.subject: str | None = None
        self.queue: str | None = None
        self.callback: Any = None
        self.subscribed = asyncio.Event()

    async def subscribe(
        self, subject: str, queue: str | None = None, cb: Any = None
    ) -> FakeSubscription:
        self.subject, self.queue, self.callback = subject, queue, cb
        self.subscribed.set()
        return self.subscription


class FakeMsg:
    def __init__(self, data: bytes, reply: str = "_INBOX.1", fail: bool = False) -> None:
        self.data = data
        self.reply = reply
        self.fail = fail
        self.responses: list[bytes] = []

    async def respond(self, payload: bytes) -> None:
        if self.fail:
            raise NatsError("connection closed")
        self.responses.append(payload)


class Service:
    tag = "bge-m3"
    loaded = True

    async def vectors(self, texts: list[str]) -> list[np.ndarray]:
        return [vector_for(text) for text in texts]


async def started() -> tuple[FakeClient, asyncio.Event, asyncio.Task[None]]:
    client = FakeClient()
    stop = asyncio.Event()
    responder = EmbedResponder(SimpleNamespace(client=client), Service())  # pyright: ignore[reportArgumentType]
    task = asyncio.create_task(responder.run(stop))
    await asyncio.wait_for(client.subscribed.wait(), timeout=5)
    return client, stop, task


async def test_the_responder_listens_on_rpc_embed_in_its_queue_group() -> None:
    client, stop, task = await started()
    assert (client.subject, client.queue) == (subjects.RPC_EMBED, "enricher")
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_a_request_is_answered_on_its_reply_subject() -> None:
    client, stop, task = await started()
    message = FakeMsg(EmbedRequest(texts=["один", "два"]).to_json_bytes())
    await client.callback(message)
    (payload,) = message.responses
    reply = EmbedReply.model_validate_json(payload)
    assert (reply.model, reply.dim, len(reply.vectors), reply.error) == ("bge-m3", 1024, 2, None)
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_a_message_without_a_reply_subject_is_ignored() -> None:
    client, stop, task = await started()
    message = FakeMsg(EmbedRequest(texts=["x"]).to_json_bytes(), reply="")
    await client.callback(message)
    assert message.responses == []
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_a_bad_request_is_answered_with_an_error_not_dropped() -> None:
    client, stop, task = await started()
    message = FakeMsg(b"garbage")
    await client.callback(message)
    assert EmbedReply.model_validate_json(message.responses[0]).error is not None
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_a_failing_respond_does_not_break_the_responder() -> None:
    client, stop, task = await started()
    await client.callback(FakeMsg(EmbedRequest(texts=["x"]).to_json_bytes(), fail=True))
    await client.callback(FakeMsg(EmbedRequest(texts=["x"]).to_json_bytes()))
    assert not task.done()
    stop.set()
    await asyncio.wait_for(task, timeout=5)


async def test_stopping_drains_the_subscription_before_returning() -> None:
    client, stop, task = await started()
    assert not client.subscription.drained
    stop.set()
    await asyncio.wait_for(task, timeout=5)
    assert client.subscription.drained
