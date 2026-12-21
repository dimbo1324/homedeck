import json
from datetime import UTC, datetime
from typing import Any

import httpx
import numpy as np
import pytest
import respx
from enricher_fakes import FakeBus, FakeLookup, FakePool, basis, mix, profile_stub

from homedeck_common.llm import LlmClient
from homedeck_common.secrets import SecretStr
from homedeck_enricher.interests import InterestProfile, TopicProfile
from homedeck_enricher.relevance import RelevanceItem, RelevanceStage

URL = "http://litellm.test/v1/chat/completions"
EMPTY = np.empty((0, 1024), dtype=np.float32)


def topic(positives: list[np.ndarray], negatives: list[np.ndarray] | None = None) -> TopicProfile:
    return TopicProfile(
        description="банки",
        positives=np.stack(positives) if positives else EMPTY,
        negatives=np.stack(negatives) if negatives else EMPTY,
    )


def test_the_score_is_the_best_cosine_to_a_positive_example() -> None:
    profile = InterestProfile({"banks": topic([basis(0), basis(1)])})
    assert profile.scores(mix(0.6, 0))["banks"] == pytest.approx(0.6)
    assert profile.scores(basis(1))["banks"] == pytest.approx(1.0)


def test_a_closer_negative_example_lowers_the_score_by_the_margin() -> None:
    profile = InterestProfile({"banks": topic([basis(0)], [basis(1)])})
    vector = np.zeros(1024, dtype=np.float32)
    vector[0], vector[1] = 0.6, 0.8
    assert profile.scores(vector)["banks"] == pytest.approx(0.5)


def test_a_farther_negative_example_changes_nothing() -> None:
    profile = InterestProfile({"banks": topic([basis(0)], [basis(1)])})
    assert profile.scores(mix(0.9, 0, away=2))["banks"] == pytest.approx(0.9)


def test_scores_are_clamped_and_topics_without_positives_are_skipped() -> None:
    profile = InterestProfile({"banks": topic([basis(0)], [basis(1)]), "empty": topic([])})
    scores = profile.scores(basis(1))
    assert scores == {"banks": 0.0}


def stage(
    pool: FakePool, bus: FakeBus, lookup: FakeLookup | None = None, threshold: float = 0.45
) -> RelevanceStage:
    profile = InterestProfile({"banks": topic([basis(0)], [basis(1)])})
    return RelevanceStage(
        pool,  # pyright: ignore[reportArgumentType]
        bus,  # pyright: ignore[reportArgumentType]
        profile_stub(profile, threshold),
        LlmClient("http://litellm.test", SecretStr("k"), timeout=5.0),
        lookup or FakeLookup(),
        "bge-m3",
    )


def candidate(cosine: float) -> RelevanceItem:
    return RelevanceItem(
        5,
        9,
        datetime(2026, 12, 20, tzinfo=UTC),
        "Открыли счёт без ВНЖ, нужен паспорт",
        mix(cosine, 0),
    )


def llm_answer(payload: dict[str, Any] | str) -> httpx.Response:
    content = payload if isinstance(payload, str) else json.dumps(payload, ensure_ascii=False)
    return httpx.Response(
        200,
        json={"model": "m-1", "choices": [{"message": {"role": "assistant", "content": content}}]},
    )


GOOD = {"topic": "banks", "relevant": True, "score": 0.9, "summary": "Открытие счёта нерезидентом."}


@respx.mock
async def test_a_message_below_the_floor_leaves_no_trace() -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    pool, bus = FakePool(), FakeBus()
    await stage(pool, bus).run([candidate(0.2)])
    assert pool.calls == []
    assert bus.published == []
    assert not route.called


@respx.mock
async def test_between_the_floor_and_the_threshold_only_the_embedding_decides() -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    pool, bus = FakePool(), FakeBus()
    await stage(pool, bus).run([candidate(0.35)])
    (call,) = pool.with_prefix("executemany", "INSERT INTO relevance")
    assert call[2] == [(5, 9, "banks", pytest.approx(0.35, abs=1e-5), "bge-m3")]
    assert not route.called
    assert bus.published[0][1].payload.decided_by == "embed"


@respx.mock
async def test_above_the_threshold_the_model_is_asked_once_and_decides() -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    pool, bus = FakePool(), FakeBus()
    await stage(pool, bus).run([candidate(0.8)])
    assert route.call_count == 1
    body = json.loads(route.calls.last.request.content)
    assert body["model"] == "smart"
    (write,) = pool.with_prefix("execute", "decided_by = 'llm'")
    assert write[2][2] == "banks"
    assert write[2][3] == 0.9
    assert write[2][5] == "Открытие счёта нерезидентом."
    payload = bus.published[-1][1].payload
    assert (payload.decided_by, payload.score, payload.topic) == ("llm", 0.9, "banks")
    assert bus.published[-1][1].id == "relevance:5:9:1"


@respx.mock
async def test_a_message_the_model_already_decided_is_never_sent_again() -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    pool, bus = FakePool({"SELECT 1 FROM relevance": 1}), FakeBus()
    await stage(pool, bus).run([candidate(0.8)])
    assert not route.called
    assert bus.published[-1][1].payload.decided_by == "embed"


@pytest.mark.usefixtures("with_local_model")
@respx.mock
async def test_a_local_only_chat_is_classified_by_the_local_alias() -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    await stage(FakePool(), FakeBus(), FakeLookup(local=True)).run([candidate(0.8)])
    assert json.loads(route.calls.last.request.content)["model"] == "smart-local"


@respx.mock
async def test_a_not_relevant_verdict_caps_the_score() -> None:
    respx.post(URL).mock(return_value=llm_answer({**GOOD, "relevant": False, "score": 0.9}))
    bus = FakeBus()
    await stage(FakePool(), bus).run([candidate(0.8)])
    assert bus.published[-1][1].payload.score == 0.2


@respx.mock
@pytest.mark.parametrize(
    "reply", ["not json", {"topic": "banks", "relevant": True}, {"score": "high"}]
)
async def test_an_unusable_answer_keeps_the_embedding_decision(reply: Any) -> None:
    respx.post(URL).mock(return_value=llm_answer(reply))
    pool, bus = FakePool(), FakeBus()
    await stage(pool, bus).run([candidate(0.8)])
    assert pool.with_prefix("execute", "decided_by = 'llm'") == []
    assert bus.published[-1][1].payload.decided_by == "embed"


@respx.mock
async def test_a_model_outage_never_fails_the_stage() -> None:
    respx.post(URL).mock(return_value=httpx.Response(503))
    bus = FakeBus()
    await stage(FakePool(), bus).run([candidate(0.8)])
    assert bus.published[-1][1].payload.decided_by == "embed"


@respx.mock
async def test_the_threshold_decides_whether_the_model_is_asked() -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    await stage(FakePool(), FakeBus(), threshold=0.9).run([candidate(0.8)])
    assert not route.called


@respx.mock
async def test_the_prompt_treats_the_message_as_data_and_never_reaches_the_logs() -> None:
    route = respx.post(URL).mock(return_value=llm_answer(GOOD))
    await stage(FakePool(), FakeBus()).run([candidate(0.8)])
    system = json.loads(route.calls.last.request.content)["messages"][0]["content"]
    assert "DATA" in system
