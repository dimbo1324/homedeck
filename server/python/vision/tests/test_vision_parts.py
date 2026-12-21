# pyright: basic, reportPrivateImportUsage=false
"""A picture or a document in a storage part that is not online waits; it is never failed."""

import asyncio
import io
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest
from common_helpers import Logs
from PIL import Image
from vision_support import (
    FakeBus,
    FakeDescriber,
    FakeStore,
    make_config,
    make_job,
    two_parts,
)

from homedeck_common.bus import HandlerRetry
from homedeck_common.events import MediaJob
from homedeck_common.storage import Storage, StorageError
from homedeck_vision import pipeline, store, waiting


def png() -> bytes:
    buffer = io.BytesIO()
    Image.new("RGB", (4, 4), "white").save(buffer, format="PNG")
    return buffer.getvalue()


def make_pipeline(
    storage: Any, journal: list[str], bus: FakeBus | None = None
) -> pipeline.Pipeline:
    return pipeline.Pipeline(
        pool=None,  # pyright: ignore[reportArgumentType]
        bus=bus or FakeBus(),  # pyright: ignore[reportArgumentType]
        describer=FakeDescriber(journal),  # pyright: ignore[reportArgumentType]
        config=make_config(),
        storage=storage,
        stop=asyncio.Event(),
    )


def job_in_part_two(msg_id: int, **overrides: Any) -> MediaJob:
    return make_job(msg_id, file_path=f"p2/chat/media/{msg_id}.png", **overrides)


@pytest.fixture
def ocr_says(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        pipeline.ocr,
        "recognize",
        lambda _path, _config: SimpleNamespace(text="text on the picture"),
    )


@pytest.mark.usefixtures("fake_store")
async def test_a_file_of_a_part_that_is_gone_makes_the_job_wait_not_fail(
    tmp_path: Path, journal: list[str], fake_store: FakeStore, logs: Logs
) -> None:
    storage = two_parts(tmp_path, present=False)
    bus = FakeBus()
    logs.start("vision")
    await make_pipeline(lambda: storage, journal, bus).run(job_in_part_two(5), 1)
    assert fake_store.waits == [5]
    assert fake_store.marks == []
    assert bus.published == []
    assert fake_store.rows[(-1001, 5)] == {"status": "deferred", "error": "part_offline"}
    line = next(item for item in logs.lines() if item["msg"] == "finished")
    assert (line["outcome"], line["waiting"], line["part"]) == ("skipped", "part_offline", 2)


@pytest.mark.usefixtures("fake_store", "ocr_says")
async def test_the_same_job_runs_when_the_part_is_back(
    tmp_path: Path, journal: list[str], fake_store: FakeStore
) -> None:
    storage = two_parts(tmp_path)
    (tmp_path / "parts/2/archive/chat/media/6.png").write_bytes(png())
    await make_pipeline(lambda: storage, journal).run(job_in_part_two(6), 1)
    assert fake_store.waits == []
    assert fake_store.finishes[0]["text"] == "text on the picture"


@pytest.mark.usefixtures("fake_store")
async def test_a_result_that_exists_is_reused_without_the_file(
    tmp_path: Path, journal: list[str], fake_store: FakeStore
) -> None:
    job = job_in_part_two(7)
    fake_store.blobs[job.sha256] = store.Blob("ocr", "words", "a description", None, "model")
    storage = two_parts(tmp_path, present=False)
    await make_pipeline(lambda: storage, journal).run(job, 1)
    assert fake_store.waits == []
    assert fake_store.finishes[0]["description"] == "a description"


@pytest.mark.usefixtures("fake_store")
async def test_a_registry_that_cannot_be_read_retries_and_leaves_no_trace(
    tmp_path: Path, journal: list[str], fake_store: FakeStore
) -> None:
    def broken() -> Storage:
        raise StorageError("the storage registry is not valid")

    with pytest.raises(HandlerRetry):
        await make_pipeline(broken, journal).run(job_in_part_two(8), 1)
    assert fake_store.waits == []
    assert fake_store.marks == []


@pytest.mark.usefixtures("fake_store", "ocr_says")
async def test_an_album_member_in_a_part_that_is_gone_is_left_out_not_waited_for(
    tmp_path: Path, journal: list[str], fake_store: FakeStore
) -> None:
    storage = two_parts(tmp_path)
    (tmp_path / "data/archive/chat/media/9.png").write_bytes(png())
    fake_store.album_members = [
        store.AlbumMember(9, "chat/media/9.png", None),
        store.AlbumMember(10, "p3/chat/media/10.png", None),
    ]
    job = make_job(9, file_path="chat/media/9.png", candidate=True, grouped_id=77)
    instance = make_pipeline(lambda: storage, journal)
    await instance.run(job, 1)
    assert fake_store.waits == []
    assert fake_store.finishes[0]["description"] is not None


def test_a_waiting_file_is_ready_when_its_part_is_online_or_names_no_known_part(
    tmp_path: Path,
) -> None:
    online = two_parts(tmp_path)
    assert waiting.part_is_back(online, job_in_part_two(1))
    assert waiting.part_is_back(online, make_job(1, file_path="chat/media/1.jpg"))
    assert waiting.part_is_back(online, make_job(1, file_path="p7/chat/media/1.jpg"))
    assert waiting.part_is_back(online, make_job(1, file_path="p2"))
    away = two_parts(tmp_path / "other", present=False)
    assert not waiting.part_is_back(away, job_in_part_two(1))


class RecordingPipeline:
    def __init__(self, failing: set[int] | None = None) -> None:
        self.ran: list[int] = []
        self.failing = failing or set()

    async def run(self, job: MediaJob, attempt: int) -> None:
        assert attempt == waiting.FINAL_ATTEMPT
        self.ran.append(job.msg_id)
        if job.msg_id in self.failing:
            raise HandlerRetry("later")


async def test_only_the_files_whose_part_is_back_are_run(
    tmp_path: Path, fake_store: FakeStore
) -> None:
    storage = two_parts(tmp_path)
    away = two_parts(tmp_path / "away", present=False)
    fake_store.waiting = [job_in_part_two(1), make_job(2, file_path="chat/media/2.jpg")]
    runner = RecordingPipeline()
    stop = asyncio.Event()
    assert await waiting.resume(None, runner, lambda: storage, stop) == 2  # type: ignore[arg-type]
    assert runner.ran == [1, 2]

    runner = RecordingPipeline()
    assert await waiting.resume(None, runner, lambda: away, stop) == 1  # type: ignore[arg-type]
    assert runner.ran == [2]


async def test_a_retry_ends_the_round_and_a_broken_registry_runs_nothing(
    tmp_path: Path, fake_store: FakeStore
) -> None:
    storage = two_parts(tmp_path)
    fake_store.waiting = [job_in_part_two(1), job_in_part_two(2)]
    runner = RecordingPipeline(failing={1})
    stop = asyncio.Event()
    assert await waiting.resume(None, runner, lambda: storage, stop) == 0  # type: ignore[arg-type]
    assert runner.ran == [1]

    def broken() -> Storage:
        raise StorageError("not valid")

    runner = RecordingPipeline()
    assert await waiting.resume(None, runner, broken, stop) == 0  # type: ignore[arg-type]
    assert runner.ran == []


async def test_nothing_waiting_is_nothing_to_do(tmp_path: Path, fake_store: FakeStore) -> None:
    storage = two_parts(tmp_path)
    fake_store.waiting = []
    runner = RecordingPipeline()
    assert await waiting.resume(None, runner, lambda: storage, asyncio.Event()) == 0  # type: ignore[arg-type]
    assert runner.ran == []


async def test_the_rows_of_a_part_that_is_away_are_left_out_of_the_selection(
    tmp_path: Path, fake_store: FakeStore
) -> None:
    away = two_parts(tmp_path, present=False)
    await waiting.resume(None, RecordingPipeline(), lambda: away, asyncio.Event())  # type: ignore[arg-type]
    assert fake_store.asked_offline == [2]
    online = two_parts(tmp_path / "online")
    await waiting.resume(None, RecordingPipeline(), lambda: online, asyncio.Event())  # type: ignore[arg-type]
    assert fake_store.asked_offline == []
