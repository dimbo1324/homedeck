# pyright: reportPrivateUsage=false
"""What reading one link writes to the log: the process line, and no URL, no page text."""

import json
from typing import Any

import pytest
from common_helpers import Logs, check_line
from test_linker_processor import (
    SECRET_TEXT,
    extracted,
    html_stub,
    link,
    make,
    reply,
    script_stub,
)

from homedeck_common.settings import LinkerConfig
from homedeck_linker import extract
from homedeck_linker.errors import Blocked, HttpFailure
from homedeck_linker.processor import Transient

ALLOWED = {
    "ts", "level", "service", "target", "msg", "trace", "process", "within", "outcome",
    "elapsed_ms", "error", "url_hash", "final_attempt", "domain", "status", "chars", "kind",
    "took_ms", "reason",
}  # fmt: skip
FORBIDDEN = ["SECRETQUERY", "/private/path", SECRET_TEXT, "token=", "example.org/private"]


@pytest.fixture
def pages(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(extract, "extract_html", html_stub(lambda: extracted(SECRET_TEXT * 5)))
    monkeypatch.setattr(extract, "looks_script_rendered", script_stub(lambda: False))


def check_all(logs: Logs) -> None:
    text = json.dumps(logs.lines())
    for word in FORBIDDEN:
        assert word not in text, word
    for line in logs.lines():
        check_line(line)
        assert set(line) <= ALLOWED, set(line) - ALLOWED


@pytest.mark.usefixtures("pages")
async def test_a_page_is_one_info_line_with_its_hash(logs: Logs, config: LinkerConfig) -> None:
    logs.start("linker")
    event = link("https://example.org/private/path?token=SECRETQUERY&x=1")
    instance, _, _ = make(config, reply())
    await instance.process(event, final_attempt=False)
    (line,) = logs.lines()
    assert (line["process"], line["outcome"], line["url_hash"]) == (
        "linker.link",
        "ok",
        event.url_hash,
    )
    assert (line["status"], line["kind"], line["domain"]) == ("ok", "page", "example.org")
    assert line["chars"] > 0
    check_all(logs)


@pytest.mark.usefixtures("pages")
async def test_the_steps_are_debug_and_inside(logs: Logs, config: LinkerConfig) -> None:
    logs.start("linker", LOG_LEVEL="debug")
    instance, _, _ = make(config, reply())
    await instance.process(link(), final_attempt=False)
    steps = [line["process"] for line in logs.lines()]
    assert steps == ["linker.fetch", "linker.extract", "linker.link"]
    assert {line["within"] for line in logs.lines()[:2]} == {"linker.link"}
    check_all(logs)


async def test_a_pdf_is_a_pdf(
    logs: Logs, config: LinkerConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    def pdf(_body: bytes, _max_chars: int) -> extract.Extracted:
        return extracted(SECRET_TEXT)

    monkeypatch.setattr(extract, "extract_pdf", pdf)
    logs.start("linker")
    instance, _, _ = make(config, reply(content_type="application/pdf"))
    await instance.process(link(), final_attempt=False)
    assert logs.last()["kind"] == "pdf"


async def test_a_transient_failure_is_a_retry(logs: Logs, config: LinkerConfig) -> None:
    logs.start("linker")
    instance, _, _ = make(config, HttpFailure(503))
    with pytest.raises(Transient):
        await instance.process(link(), final_attempt=False)
    done = next(line for line in logs.lines() if line["msg"] == "finished")
    assert done["outcome"] == "retry"
    check_all(logs)


async def test_a_refused_host_is_an_answer_not_a_failure(logs: Logs, config: LinkerConfig) -> None:
    logs.start("linker")
    instance, _, _ = make(config, Blocked("the host resolves to a non-public address"))
    result: Any = await instance.process(link(), final_attempt=False)
    done = logs.last()
    assert (done["outcome"], done["status"]) == ("ok", result.status)
    check_all(logs)
