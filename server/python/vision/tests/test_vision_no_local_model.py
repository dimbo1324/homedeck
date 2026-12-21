# pyright: basic, reportPrivateImportUsage=false
"""A machine without a local model (Q71): a picture of a `local_only` chat is not described,
and the job says so instead of retrying for ever."""

from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast

import pytest
from common_helpers import Logs
from test_vision_describe import CountingLookup, FakeLlm
from test_vision_logging import make_pipeline, png
from vision_support import FakeDescriber, FakeStore, make_job, write_media

from homedeck_common.llm import LlmClient
from homedeck_common.privacy import LocalModelUnavailableError
from homedeck_vision import pipeline
from homedeck_vision.describe import Describer
from homedeck_vision.pipeline import NO_DESCRIPTION

pytestmark = pytest.mark.usefixtures("without_local_model")


class OpenLookup(CountingLookup):
    async def any_local_only(self, chat_ids: Any) -> bool:
        self.asked += 1
        return False


async def test_a_public_chat_is_described_by_the_cloud_twin() -> None:
    llm = FakeLlm()
    await Describer(cast("LlmClient", llm), OpenLookup()).describe(-1001, ["data:image/png;x"])
    alias, _ = llm.requests[0]
    assert alias.value == "small"


async def test_a_local_only_chat_is_not_described_at_all() -> None:
    llm = FakeLlm()
    describer = Describer(cast("LlmClient", llm), CountingLookup())
    with pytest.raises(LocalModelUnavailableError):
        await describer.describe(-1001, ["data:image/png;x"])
    assert llm.requests == []


@pytest.fixture
def ocr_text(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(pipeline.ocr, "recognize", lambda _p, _c: SimpleNamespace(text="short"))


@pytest.mark.usefixtures("journal", "ocr_text")
async def test_the_job_ends_done_with_its_text_and_a_visible_reason(
    archive: Path, fake_store: FakeStore, logs: Logs, journal: list[str]
) -> None:
    logs.start("vision")
    describer = FakeDescriber(journal)
    describer.error = LocalModelUnavailableError("a local_only chat and no local model")
    instance = make_pipeline(archive, journal)
    instance._describer = describer  # pyright: ignore[reportAttributeAccessIssue]
    job = make_job(7, candidate=True, file_path=write_media(archive, 7, png(), "png"))
    await instance.run(job, 1)
    (finish,) = fake_store.finishes
    assert (finish["text"], finish["description"]) == ("short", None)
    assert finish["note"] == NO_DESCRIPTION
    assert fake_store.rows[(job.chat_id, job.msg_id)]["status"] == "done"
    line = logs.last()
    assert (line["outcome"], line["llm_skipped"]) == ("ok", "no_local_model")


@pytest.mark.usefixtures("journal", "ocr_text")
async def test_a_description_that_is_not_needed_leaves_no_note(
    archive: Path, fake_store: FakeStore, journal: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    instance = make_pipeline(archive, journal)
    long = SimpleNamespace(text="x" * 100)
    monkeypatch.setattr(pipeline.ocr, "recognize", lambda _p, _c: long)
    job = make_job(8, file_path=write_media(archive, 8, png(), "png"))
    await instance.run(job, 1)
    assert fake_store.finishes[0]["note"] is None
