# pyright: basic, reportPrivateImportUsage=false
"""A machine without a local model (Q71): a `local_only` chat's text reaches no model, and the
work says so instead of retrying."""

import json
from typing import Any

import httpx
import pytest
import respx
from common_helpers import Logs
from enricher_fakes import FakeBus, FakeLookup, FakePool, vector_for
from test_enricher_relevance import GOOD, URL, candidate, llm_answer, stage
from test_enricher_topics import llm, no_progress

from homedeck_enricher import topics
from homedeck_enricher.topics import Cluster

pytestmark = pytest.mark.usefixtures("without_local_model")


class ByChat(FakeLookup):
    """Chats in `private` are `local_only`."""

    def __init__(self, private: set[int]) -> None:
        super().__init__()
        self.private = private

    async def any_local_only(self, chat_ids: Any) -> bool:
        return bool(self.private.intersection(chat_ids))

    async def any_local_only_anywhere(self) -> bool:
        return bool(self.private)


def made(keywords: list[str], samples: list[tuple[str, int]]) -> Cluster:
    return Cluster(
        keywords=keywords,
        members=[0, 1],
        scores=[0.9, 0.8],
        centroid=vector_for("c"),
        samples=[text for text, _ in samples],
        sample_chats=[chat for _, chat in samples],
        chats=sorted({chat for _, chat in samples}),
    )


def answer() -> httpx.Response:
    return httpx.Response(
        200,
        json={
            "model": "m",
            "choices": [{"message": {"role": "assistant", "content": '{"label": "Банки"}'}}],
        },
    )


@respx.mock
async def test_a_local_only_chat_keeps_the_vector_decision_and_says_so(logs: Logs) -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    logs.start("enricher", LOG_LEVEL="debug")
    bus = FakeBus()
    await stage(FakePool(), bus, FakeLookup(local=True)).run([candidate(0.8)])
    assert not route.called
    assert bus.published[-1][1].payload.decided_by == "embed"
    done = next(
        line
        for line in logs.lines()
        if line["msg"] == "finished" and line["process"] == "enricher.relevance"
    )
    assert (done["outcome"], done["llm_skipped"], done["decided_by"]) == (
        "ok",
        "no_local_model",
        "embed",
    )


@respx.mock
async def test_a_public_chat_is_still_classified_by_the_cloud_twin() -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    await stage(FakePool(), FakeBus(), FakeLookup(local=False)).run([candidate(0.8)])
    assert json.loads(route.calls.last.request.content)["model"] == "smart"


@respx.mock
async def test_the_samples_of_a_local_only_chat_are_never_in_a_prompt() -> None:
    route = respx.post(URL).mock(return_value=answer())
    clusters = [made(["банк", "карта"], [("открытый текст", 1), ("ПРИВАТНЫЙ ТЕКСТ", 2)])]
    labelled = await topics.refine_labels(clusters, [1, 2], llm(), ByChat({2}), no_progress)
    body = json.loads(route.calls.last.request.content)
    sent = json.dumps(body, ensure_ascii=False)
    assert "открытый текст" in sent
    assert "ПРИВАТНЫЙ" not in sent
    assert "банк" not in sent, "a cluster that draws on a private chat sends no keywords"
    assert body["model"] == "small"
    assert (labelled, clusters[0].label) == (1, "Банки")


@respx.mock
async def test_keywords_go_along_when_no_chat_of_the_cluster_is_private() -> None:
    route = respx.post(URL).mock(return_value=answer())
    clusters = [made(["банк"], [("открытый текст", 1)])]
    await topics.refine_labels(clusters, [1, 2], llm(), ByChat({2}), no_progress)
    assert "банк" in json.dumps(json.loads(route.calls.last.request.content), ensure_ascii=False)


@respx.mock
async def test_a_cluster_with_nothing_else_is_labelled_by_its_keywords() -> None:
    route = respx.post(URL).mock(return_value=answer())
    clusters = [made(["банк", "карта", "счёт"], [("ПРИВАТНЫЙ ТЕКСТ", 2)])]
    labelled = await topics.refine_labels(clusters, [1, 2], llm(), ByChat({2}), no_progress)
    assert not route.called
    assert (labelled, clusters[0].label) == (0, "банк, карта, счёт")


@respx.mock
async def test_when_every_chat_is_local_only_no_model_is_asked() -> None:
    route = respx.post(URL).mock(return_value=answer())
    clusters = [made(["банк"], [("ПРИВАТНЫЙ ТЕКСТ", 2)])]
    assert await topics.refine_labels(clusters, [2], llm(), ByChat({2}), no_progress) == 0
    assert not route.called
    assert clusters[0].label == "банк"


@respx.mock
async def test_a_sample_of_an_unknown_chat_counts_as_private() -> None:
    route = respx.post(URL).mock(return_value=answer())
    unmarked = Cluster(
        keywords=["банк"],
        members=[0],
        scores=[0.9],
        centroid=vector_for("c"),
        samples=["текст"],
    )
    await topics.refine_labels([unmarked], [1], llm(), ByChat(set()), no_progress)
    assert not route.called
