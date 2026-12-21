# pyright: basic, reportPrivateImportUsage=false
"""What a vision job writes to the log: the process line, its fields, and no words."""

import asyncio
import io
import json
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest
from common_helpers import Logs, check_line
from PIL import Image
from vision_support import (
    FakeBus,
    FakeDescriber,
    FakeStore,
    fixed_storage,
    make_config,
    make_job,
    write_media,
)

from homedeck_common.events import MediaType
from homedeck_vision import documents, pipeline


def png() -> bytes:
    buffer = io.BytesIO()
    Image.new("RGB", (4, 4), "white").save(buffer, format="PNG")
    return buffer.getvalue()


OCR_WORDS = "invoice for Maria Gonzalez, phone 099 123 456"
ALLOWED = {
    "ts", "level", "service", "target", "msg", "trace", "process", "within", "outcome",
    "elapsed_ms", "error", "chat_id", "msg_id", "sha256", "attempt", "kind", "chars", "pages",
    "described", "reused", "reason", "ocr_chars", "album",
}  # fmt: skip


def make_pipeline(archive: Path, journal: list[str]) -> pipeline.Pipeline:
    return pipeline.Pipeline(
        pool=None,  # pyright: ignore[reportArgumentType]
        bus=FakeBus(),  # pyright: ignore[reportArgumentType]
        describer=FakeDescriber(journal),  # pyright: ignore[reportArgumentType]
        config=make_config(),
        storage=fixed_storage(archive),
        stop=asyncio.Event(),
    )


@pytest.fixture
def ocr_says(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        pipeline.ocr, "recognize", lambda _path, _config: SimpleNamespace(text=OCR_WORDS)
    )


def check_privacy(logs: Logs) -> None:
    text = json.dumps(logs.lines())
    for words in (OCR_WORDS, "Maria", "099 123", "a cat on a sofa"):
        assert words not in text
    for line in logs.lines():
        check_line(line)
        assert set(line) <= ALLOWED, set(line) - ALLOWED


@pytest.mark.usefixtures("fake_store", "ocr_says")
async def test_a_photo_with_text_is_one_info_line(
    logs: Logs,
    archive: Path,
    journal: list[str],
) -> None:
    logs.start("vision")
    job = make_job(1, file_path=write_media(archive, 1))
    await make_pipeline(archive, journal).run(job, 1)
    (line,) = logs.lines()
    assert line["process"] == "vision.job"
    assert line["outcome"] == "ok"
    assert (line["chat_id"], line["msg_id"], line["sha256"]) == (-1001, 1, job.sha256)
    assert (line["kind"], line["chars"], line["described"]) == ("ocr", len(OCR_WORDS), False)
    check_privacy(logs)


@pytest.mark.usefixtures("fake_store", "ocr_says")
async def test_the_steps_are_debug(
    logs: Logs,
    archive: Path,
    journal: list[str],
) -> None:
    logs.start("vision", LOG_LEVEL="debug")
    job = make_job(2, candidate=True, file_path=write_media(archive, 2, png(), "png"))
    await make_pipeline(archive, journal).run(job, 1)
    processes = [line["process"] for line in logs.lines()]
    assert processes == ["vision.ocr", "vision.describe", "vision.job"]
    steps = [line for line in logs.lines() if line["process"] != "vision.job"]
    assert {line["within"] for line in steps} == {"vision.job"}
    assert logs.last()["described"] is True
    assert logs.last()["kind"] == "vision"
    check_privacy(logs)


async def test_a_sticker_is_skipped(
    logs: Logs,
    archive: Path,
    journal: list[str],
    fake_store: FakeStore,
) -> None:
    logs.start("vision")
    job = make_job(3, mime="image/gif")
    await make_pipeline(archive, journal).run(job, 1)
    (line,) = logs.lines()
    assert (line["outcome"], line["reason"]) == ("skipped", "a GIF")


async def test_an_unsupported_document_is_skipped_with_the_reason(
    logs: Logs,
    archive: Path,
    journal: list[str],
    fake_store: FakeStore,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def refuse(_path: Path, _config: Any) -> Any:
        raise documents.UnsupportedDocumentError("only PDF and DOCX are read")

    monkeypatch.setattr(documents, "extract", refuse)
    logs.start("vision")
    job = make_job(
        4, media_type=MediaType.DOCUMENT, file_path=write_media(archive, 4, suffix="xls")
    )
    await make_pipeline(archive, journal).run(job, 1)
    (line,) = logs.lines()
    assert (line["outcome"], line["reason"]) == ("skipped", "only PDF and DOCX are read")


@pytest.mark.usefixtures("fake_store")
async def test_a_failed_job_says_failed_without_the_words(
    logs: Logs,
    archive: Path,
    journal: list[str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def broken(_path: Path, _config: Any) -> Any:
        raise pipeline.ocr.UnreadableImageError(OCR_WORDS)

    monkeypatch.setattr(pipeline.ocr, "recognize", broken)
    logs.start("vision")
    job = make_job(5, file_path=write_media(archive, 5))
    with pytest.raises(Exception, match="not a readable picture"):
        await make_pipeline(archive, journal).run(job, 1)
    line = next(item for item in logs.lines() if item["msg"] == "finished")
    assert line["outcome"] == "failed"
    assert line["error"].startswith("HandlerFatal")


async def test_a_job_on_a_machine_without_vision_is_skipped_with_its_reason(
    archive: Path, fake_store: FakeStore, journal: list[str]
) -> None:
    instance = make_pipeline(archive, journal)
    instance._config = make_config(enabled=False)  # pyright: ignore[reportAttributeAccessIssue]
    job = make_job(31, file_path=write_media(archive, 31, png(), "png"))
    await instance.run(job, 1)
    assert fake_store.marks == [(31, "skipped", pipeline.VISION_OFF)]
    assert fake_store.finishes == []
