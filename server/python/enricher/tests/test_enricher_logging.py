# pyright: basic, reportPrivateImportUsage=false
"""What the enricher's units of work write to the log: process lines, ids and counts only."""

import json
from datetime import UTC, datetime, timedelta
from typing import Any

import pytest
import respx
from common_helpers import Logs, check_line
from enricher_fakes import FakeBus, FakeLookup, FakePool, mix
from test_enricher_msg_pipeline import TEXT, fake_store, item, pipeline  # noqa: F401
from test_enricher_relevance import GOOD, URL, candidate, llm_answer, stage
from test_enricher_topics import cluster

from homedeck_common.bus import Delivery
from homedeck_common.events import Envelope, PeriodJob
from homedeck_enricher import jobs, topics
from homedeck_enricher.jobs import JobsHandler
from homedeck_enricher.relevance import RelevanceItem

ALLOWED = {
    "ts", "level", "service", "target", "msg", "trace", "process", "within", "outcome",
    "elapsed_ms", "error", "chat_id", "msg_id", "items", "texts", "computed", "reused",
    "decided_by", "score", "clusters", "labelled", "requested_by", "added", "removed", "alias",
    "model", "prompt_tokens", "completion_tokens", "estimated", "fallbacks",
}  # fmt: skip
WORDS = ["Открыли счёт", "нужен паспорт", "Открытие счёта нерезидентом", "банк"]


def check_all(logs: Logs) -> None:
    text = json.dumps(logs.lines(), ensure_ascii=False)
    for word in WORDS:
        assert word not in text, word
    for line in logs.lines():
        check_line(line)
        assert set(line) <= ALLOWED, set(line) - ALLOWED


@pytest.mark.usefixtures("fake_store")
async def test_an_embedding_batch_is_a_debug_process(logs: Logs, cache: Any, embedder: Any) -> None:
    logs.start("enricher", LOG_LEVEL="debug")
    pipe, _, _ = pipeline(embedder, cache)
    await pipe.process([item(1), item(2, text=None)])
    line = next(entry for entry in logs.lines() if entry["process"] == "enricher.embed")
    assert (line["outcome"], line["items"], line["texts"], line["computed"]) == ("ok", 2, 1, 1)
    check_all(logs)


@pytest.mark.usefixtures("fake_store")
async def test_a_batch_with_nothing_to_embed_is_skipped(
    logs: Logs, cache: Any, embedder: Any
) -> None:
    logs.start("enricher", LOG_LEVEL="debug")
    pipe, _, _ = pipeline(embedder, cache)
    await pipe.process([item(1, text=None)])
    assert logs.last()["outcome"] == "skipped"


async def test_nothing_of_the_batch_at_info(logs: Logs, cache: Any, embedder: Any) -> None:
    logs.start("enricher")
    pipe, _, _ = pipeline(embedder, cache)
    await pipe.process([item(1)])
    assert logs.lines() == []


@respx.mock
async def test_a_relevance_decision_says_who_decided(logs: Logs) -> None:
    respx.post(URL).mock(return_value=llm_answer(GOOD))
    logs.start("enricher", LOG_LEVEL="debug")
    await stage(FakePool(), FakeBus()).run([candidate(0.8)])
    line = next(
        entry
        for entry in logs.lines()
        if entry["process"] == "enricher.relevance" and entry["msg"] == "finished"
    )
    assert (line["decided_by"], line["chat_id"], line["msg_id"]) == ("llm", 5, 9)
    check_all(logs)


@respx.mock
async def test_below_the_floor_is_skipped(logs: Logs) -> None:
    logs.start("enricher", LOG_LEVEL="debug")
    low = RelevanceItem(5, 9, datetime(2026, 12, 20, tzinfo=UTC), TEXT, mix(0.2, 0))
    await stage(FakePool(), FakeBus()).run([low])
    assert logs.last()["outcome"] == "skipped"


async def test_a_topics_run_counts_texts_clusters_and_labels(
    logs: Logs, monkeypatch: pytest.MonkeyPatch
) -> None:
    corpus = topics.Corpus([1, 1], [1, 2], ["a", "b"], None)  # pyright: ignore[reportArgumentType]
    clusters = [cluster(["банк", "счёт"])]

    async def load(*_args: Any) -> topics.Corpus:
        return corpus

    async def fit(_corpus: Any, _progress: Any) -> list[topics.Cluster]:
        return clusters

    async def refine(*_args: Any) -> int:
        return 1

    async def store(*_args: Any) -> None:
        return None

    for name, function in [
        ("load_corpus", load),
        ("_fit_with_keepalive", fit),
        ("refine_labels", refine),
        ("store_clusters", store),
    ]:
        monkeypatch.setattr(topics, name, function)
    logs.start("enricher")
    start = datetime(2026, 12, 1, tzinfo=UTC)
    handler = JobsHandler(FakePool(), None, FakeLookup(), "bge-m3")  # pyright: ignore[reportArgumentType]
    envelope = Envelope[PeriodJob].new(
        "job.topics",
        "scheduler",
        PeriodJob.model_validate({"from": start, "to": start + timedelta(days=7)}),
    )
    await handler(Delivery(_Msg(envelope.encode()), 1))  # pyright: ignore[reportArgumentType]
    (line,) = logs.lines()
    assert line["process"] == "enricher.topics"
    assert (line["texts"], line["clusters"], line["labelled"]) == (2, 1, 1)
    assert line["outcome"] == "ok"
    check_all(logs)
    assert jobs  # the handler module is the one under test


class _Msg:
    def __init__(self, data: bytes) -> None:
        self.subject = "job.topics"
        self.data = data
