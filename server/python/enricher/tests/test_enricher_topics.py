import json
from datetime import UTC, datetime
from typing import Any, cast

import httpx
import numpy as np
import pytest
import respx
from enricher_fakes import FakeLookup, vector_for

from homedeck_common.llm import LlmClient
from homedeck_common.secrets import SecretStr
from homedeck_enricher import topics
from homedeck_enricher.topics import Cluster

URL = "http://litellm.test/v1/chat/completions"


def cluster(keywords: list[str]) -> Cluster:
    return Cluster(
        keywords=keywords,
        members=[0, 1],
        scores=[0.9, 0.8],
        centroid=vector_for("c"),
        samples=["пример один", "пример два"],
    )


def llm() -> LlmClient:
    return LlmClient("http://litellm.test", SecretStr("k"), timeout=5.0)


async def no_progress() -> None:
    return None


@pytest.mark.usefixtures("with_local_model")
@respx.mock
async def test_labels_are_refined_by_the_local_model_and_cut_to_length() -> None:
    long_label = "Очень " * 40
    route = respx.post(URL).mock(
        return_value=httpx.Response(
            200,
            json={
                "model": "m",
                "choices": [
                    {"message": {"role": "assistant", "content": json.dumps({"label": long_label})}}
                ],
            },
        )
    )
    clusters = [cluster(["банк", "счёт", "карта"])]
    ticks: list[int] = []

    async def progress() -> None:
        ticks.append(1)

    await topics.refine_labels(clusters, [1, 2], llm(), FakeLookup(local=True), progress)
    assert json.loads(route.calls.last.request.content)["model"] == "local-small"
    assert clusters[0].label.startswith("Очень")
    assert len(clusters[0].label) <= topics.LABEL_CHARS
    assert ticks == [1]


@respx.mock
async def test_keywords_stand_in_when_the_model_fails() -> None:
    respx.post(URL).mock(return_value=httpx.Response(500))
    clusters = [cluster(["банк", "счёт", "карта", "комиссия"]), cluster([])]
    await topics.refine_labels(clusters, [1], llm(), FakeLookup(), no_progress)
    assert clusters[0].label == "банк, счёт, карта"
    assert clusters[1].label == "topic"


@pytest.mark.usefixtures("with_local_model")
@respx.mock
async def test_only_the_largest_topics_are_sent_to_the_model() -> None:
    route = respx.post(URL).mock(
        return_value=httpx.Response(
            200,
            json={
                "model": "m",
                "choices": [{"message": {"role": "assistant", "content": '{"label": "x"}'}}],
            },
        )
    )
    clusters = [cluster(["k"]) for _ in range(topics.LABELLED_TOPICS + 5)]
    await topics.refine_labels(clusters, [1], llm(), FakeLookup(), no_progress)
    assert route.call_count == topics.LABELLED_TOPICS


@respx.mock
async def test_an_answer_without_a_label_keeps_the_keyword_label() -> None:
    respx.post(URL).mock(
        return_value=httpx.Response(
            200,
            json={
                "model": "m",
                "choices": [{"message": {"role": "assistant", "content": '{"other": 1}'}}],
            },
        )
    )
    clusters = [cluster(["банк"])]
    await topics.refine_labels(clusters, [1], llm(), FakeLookup(), no_progress)
    assert clusters[0].label == "банк"


async def seed(pool: Any, count: int) -> tuple[datetime, datetime]:
    async with pool.acquire() as connection:
        await connection.execute("SELECT hd_ensure_month_partition('2026-12-10T00:00:00Z')")
        for n in range(count):
            date = datetime(2026, 12, 10, 10, n % 60, tzinfo=UTC)
            await connection.execute(
                "INSERT INTO messages (chat_id, msg_id, date, text) VALUES (1, $1, $2, $3)",
                n,
                date,
                f"сообщение номер {n} про банки",
            )
            literal = "[" + ",".join(f"{value:.6g}" for value in vector_for(str(n)).tolist()) + "]"
            await connection.execute(
                "INSERT INTO embeddings (chat_id, msg_id, kind, date, model, text_sha256, vec) "
                "VALUES (1, $1, 'text', $2, 'bge-m3', 'x', $3::text::halfvec)",
                n,
                date,
                literal,
            )
    return datetime(2026, 12, 1, tzinfo=UTC), datetime(2026, 12, 20, tzinfo=UTC)


@pytest.mark.integration
async def test_a_small_period_gives_no_corpus(pool: Any) -> None:
    start, end = await seed(pool, topics.MIN_DOCS - 1)
    assert await topics.load_corpus(pool, "bge-m3", start, end) is None


@pytest.mark.integration
async def test_every_message_is_loaded_below_the_cap(pool: Any) -> None:
    start, end = await seed(pool, 60)
    corpus = await topics.load_corpus(pool, "bge-m3", start, end)
    assert corpus is not None
    assert len(corpus.msg_ids) == 60
    assert corpus.embeddings.shape == (60, 1024)
    assert np.allclose(corpus.embeddings[0], vector_for(str(corpus.msg_ids[0])), atol=1e-4)


@pytest.mark.integration
async def test_above_the_cap_the_sample_is_bounded_and_repeatable(
    pool: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    start, end = await seed(pool, 200)
    monkeypatch.setattr(topics, "MAX_DOCS", 40)
    first = await topics.load_corpus(pool, "bge-m3", start, end)
    second = await topics.load_corpus(pool, "bge-m3", start, end)
    assert first is not None
    assert second is not None
    assert topics.MIN_DOCS <= len(first.msg_ids) <= 50
    assert sorted(first.msg_ids) == sorted(second.msg_ids)


@pytest.mark.integration
async def test_stored_clusters_replace_the_topics_of_the_same_period(pool: Any) -> None:
    start, end = await seed(pool, 60)
    corpus = await topics.load_corpus(pool, "bge-m3", start, end)
    assert corpus is not None
    one = cluster(["банк"])
    one.members, one.scores, one.label = [0, 1, 2], [0.9, 0.8, 0.7], "Банки"
    await topics.store_clusters(pool, corpus, [one], "bge-m3", start, end)
    await topics.store_clusters(pool, corpus, [one], "bge-m3", start, end)
    assert await pool.fetchval("SELECT count(*) FROM topics") == 1
    assert await pool.fetchval("SELECT count(*) FROM message_topics") == 3
    assert await pool.fetchval("SELECT label FROM topics") == "Банки"
    assert await pool.fetchval("SELECT size FROM topics") == 3


@pytest.mark.integration
def test_well_separated_groups_become_topics() -> None:
    rng = np.random.default_rng(1)
    centres = [np.eye(1024, dtype=np.float32)[i] for i in range(3)]
    vocab = [
        ["банк", "счёт", "карта"],
        ["виза", "паспорт", "документы"],
        ["аренда", "квартира", "жильё"],
    ]
    texts: list[str] = []
    rows: list[np.ndarray[Any, Any]] = []
    for group in range(3):
        for n in range(80):
            noise = rng.normal(0, 0.02, 1024).astype(np.float32)
            vector: np.ndarray[Any, Any] = centres[group] + noise
            rows.append(cast("np.ndarray[Any, Any]", vector / np.linalg.norm(vector)))
            texts.append(" ".join(vocab[group] * 2) + f" вариант{n % 5}")
    corpus = topics.Corpus(
        list(range(240)), list(range(240)), texts, np.stack(rows).astype(np.float32)
    )
    clusters = topics.fit_clusters(corpus)
    assert len(clusters) >= 3
    assert all(len(cluster.members) >= 8 for cluster in clusters)
    assert all(cluster.centroid.shape == (1024,) for cluster in clusters)
    named = [
        [words for words in vocab if set(" ".join(cluster.keywords[:3]).split()) <= set(words)]
        for cluster in clusters
    ]
    assert all(len(groups) == 1 for groups in named), [cluster.keywords for cluster in clusters]
    assert {tuple(groups[0]) for groups in named} == {tuple(words) for words in vocab}
