# pyright: reportPrivateUsage=false
from collections.abc import Callable
from typing import Any

import httpx
import pytest
import structlog

from homedeck_common import urls
from homedeck_common.events import LinkFound, LinkResult, utc_now
from homedeck_common.settings import LinkerConfig
from homedeck_linker import extract, processor, video
from homedeck_linker.browser import BrowserUnavailable
from homedeck_linker.errors import (
    Blocked,
    HttpFailure,
    PermanentError,
    Skipped,
    TooLarge,
    TransientError,
    Unsupported,
)
from homedeck_linker.fetcher import RawResponse
from homedeck_linker.processor import Processor, Transient

SECRET_TEXT = "TOP-SECRET-PAGE-TEXT"


class FakeFetcher:
    def __init__(self, outcome: Any) -> None:
        self.outcome = outcome
        self.calls: list[dict[str, Any]] = []

    async def get_following(self, url: str, **kwargs: Any) -> RawResponse:
        self.calls.append({"url": url, **kwargs})
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


class FakeRobots:
    def __init__(self, problem: Exception | None = None) -> None:
        self.problem = problem

    async def check(self, url: str) -> None:
        if self.problem:
            raise self.problem


class FakeRenderer:
    def __init__(self, outcome: Any) -> None:
        self.outcome = outcome
        self.urls: list[str] = []

    async def render(self, url: str) -> tuple[str, str | None]:
        self.urls.append(url)
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


def reply(
    body: bytes = b"<html></html>",
    content_type: str = "text/html",
    url: str = "https://example.org/final?utm_source=x&id=2",
) -> RawResponse:
    return RawResponse(200, httpx.Headers({"content-type": content_type}), body, url)


def link(url: str = "https://example.org/page?token=SECRETQUERY&utm_source=a") -> LinkFound:
    normalized = urls.normalize(url) or url
    return LinkFound(
        url=url, url_hash=urls.url_hash(normalized), chat_id=-1, msg_id=7, date=utc_now()
    )


def make(
    config: LinkerConfig,
    outcome: Any,
    robots: FakeRobots | None = None,
    renderer: FakeRenderer | None = None,
) -> tuple[Processor, FakeFetcher, FakeRenderer]:
    fetcher = FakeFetcher(outcome)
    browser = renderer or FakeRenderer(("<p>x</p>", None))
    return Processor(config, fetcher, robots or FakeRobots(), browser), fetcher, browser  # pyright: ignore[reportArgumentType]


def extracted(text: str, title: str | None = "T", lang: str | None = "es") -> extract.Extracted:
    return extract.Extracted(title=title, text=text, lang=lang, extractor="trafilatura")


def html_stub(
    get: Callable[[], extract.Extracted | None],
) -> Callable[[Any, str, int], extract.Extracted | None]:
    def stub(_body: Any, _url: str, _max_chars: int) -> extract.Extracted | None:
        return get()

    return stub


def script_stub(get: Callable[[], bool]) -> Callable[[bytes], bool]:
    def stub(_body: bytes) -> bool:
        return get()

    return stub


@pytest.fixture
def stub_html(monkeypatch: pytest.MonkeyPatch) -> dict[str, Any]:
    state: dict[str, Any] = {"result": extracted("a" * 400), "script": False}
    monkeypatch.setattr(extract, "extract_html", html_stub(lambda: state["result"]))
    monkeypatch.setattr(extract, "looks_script_rendered", script_stub(lambda: state["script"]))
    return state


async def test_a_page_becomes_an_ok_result_with_its_final_address_and_type(
    config: LinkerConfig, stub_html: dict[str, Any]
) -> None:
    instance, fetcher, _ = make(config, reply())
    event = link()
    result = await instance.process(event, final_attempt=False)
    assert result.status == "ok"
    assert result.error is None
    assert (result.title, result.lang, result.extractor, result.content_type) == (
        "T",
        "es",
        "trafilatura",
        "text/html",
    )
    assert result.text == "a" * 400
    assert result.final_url == "https://example.org/final?id=2"
    assert result.url_hash == event.url_hash
    assert result.domain == "example.org"
    assert "utm_source" not in result.url
    assert "token=SECRETQUERY" in result.url
    call = fetcher.calls[0]
    assert call["url"] == urls.normalize(event.url)
    assert callable(call["gate"])
    assert callable(call["before_hop"])


async def test_telegram_links_are_never_fetched(config: LinkerConfig) -> None:
    instance, fetcher, _ = make(config, reply())
    for url in [
        "https://t.me/uy_docs/10",
        "https://t.me/c/123/4",
        "https://t.me/+AbCd",
        "t.me/somechat",
    ]:
        result = await instance.process(link(url), final_attempt=False)
        assert result.status == "skipped", url
    assert fetcher.calls == []


async def test_something_that_is_not_a_web_address_is_skipped(config: LinkerConfig) -> None:
    instance, fetcher, _ = make(config, reply())
    result = await instance.process(
        LinkFound(url="http://", url_hash="h", chat_id=1, msg_id=1, date=utc_now()),
        final_attempt=False,
    )
    assert result.status == "skipped"
    assert result.url_hash == "h"
    assert fetcher.calls == []


@pytest.mark.parametrize(
    ("problem", "status"),
    [
        (Blocked("the host resolves to a non-public address"), "blocked"),
        (TooLarge("the page is larger than the limit"), "too_large"),
        (Unsupported("image/png"), "unsupported"),
        (HttpFailure(404), "http_404"),
        (HttpFailure(403), "http_403"),
        (PermanentError("too many redirects"), "error"),
        (Skipped("robots.txt does not allow this page"), "skipped"),
    ],
)
async def test_answers_that_will_not_change_become_results_with_their_status(
    config: LinkerConfig, problem: Exception, status: str
) -> None:
    instance, _, _ = make(config, problem)
    result = await instance.process(link(), final_attempt=False)
    assert result.status == status
    assert result.error == getattr(problem, "reason", None)
    assert result.text is None


@pytest.mark.parametrize(
    "problem",
    [HttpFailure(503), HttpFailure(429), HttpFailure(500), TransientError("the request timed out")],
)
async def test_trouble_that_may_pass_is_retried_until_the_last_delivery(
    config: LinkerConfig, problem: Exception
) -> None:
    instance, _, _ = make(config, problem)
    with pytest.raises(Transient):
        await instance.process(link(), final_attempt=False)
    result = await instance.process(link(), final_attempt=True)
    assert result.status == getattr(problem, "status", "error")
    assert result.error


async def test_a_robots_refusal_is_a_skipped_result_and_the_hook_is_the_robots_check(
    config: LinkerConfig,
) -> None:
    robots = FakeRobots(Skipped("robots.txt does not allow this page"))
    instance, fetcher, _ = make(config, reply(), robots)
    assert fetcher.outcome is not None
    fetcher.outcome = Skipped("robots.txt does not allow this page")
    result = await instance.process(link(), final_attempt=False)
    assert result.status == "skipped"
    assert fetcher.calls[0]["before_hop"] == robots.check


async def test_a_thin_script_shell_is_read_again_in_the_browser_and_the_longer_text_wins(
    config: LinkerConfig, stub_html: dict[str, Any], monkeypatch: pytest.MonkeyPatch
) -> None:
    stub_html["result"] = extracted("tiny")
    stub_html["script"] = True
    calls: list[str] = []

    def second(body: Any, url: str, max_chars: int) -> extract.Extracted:
        calls.append(url)
        return extracted("rendered " * 40, title="Rendered")

    instance, _fetcher, browser = make(
        config, reply(), renderer=FakeRenderer(("<html>x</html>", "Fallback title"))
    )
    first_calls = {"n": 0}

    def alternate(body: Any, url: str, max_chars: int) -> extract.Extracted:
        first_calls["n"] += 1
        return stub_html["result"] if first_calls["n"] == 1 else second(body, url, max_chars)

    monkeypatch.setattr(extract, "extract_html", alternate)
    result = await instance.process(link(), final_attempt=False)
    assert browser.urls == ["https://example.org/final?utm_source=x&id=2"]
    assert result.extractor == "trafilatura+playwright"
    assert result.title == "Rendered"
    assert (result.text or "").startswith("rendered")


async def test_the_browser_is_not_used_when_the_text_is_long_enough_or_the_page_is_not_a_shell(
    config: LinkerConfig, stub_html: dict[str, Any]
) -> None:
    instance, _, browser = make(config, reply())
    stub_html["script"] = True
    stub_html["result"] = extracted("a" * config.js_fallback_below_chars)
    await instance.process(link(), final_attempt=False)
    stub_html["script"] = False
    stub_html["result"] = extracted("tiny")
    result = await instance.process(link(), final_attempt=False)
    assert browser.urls == []
    assert result.text == "tiny"


async def test_a_browser_that_fails_leaves_the_plain_result(
    config: LinkerConfig, stub_html: dict[str, Any]
) -> None:
    stub_html["result"] = extracted("tiny")
    stub_html["script"] = True
    instance, _, _ = make(
        config, reply(), renderer=FakeRenderer(BrowserUnavailable("TimeoutError"))
    )
    result = await instance.process(link(), final_attempt=False)
    assert result.status == "ok"
    assert result.text == "tiny"
    assert result.extractor == "trafilatura"


async def test_a_page_with_no_text_even_after_the_browser_is_ok_with_a_note(
    config: LinkerConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(extract, "extract_html", html_stub(lambda: None))
    monkeypatch.setattr(extract, "looks_script_rendered", script_stub(lambda: True))
    instance, _, browser = make(config, reply(), renderer=FakeRenderer(("<html></html>", None)))
    result = await instance.process(link(), final_attempt=False)
    assert (result.status, result.error, result.text) == ("ok", "no readable text", None)
    assert len(browser.urls) == 1


async def test_a_shorter_rendered_text_does_not_replace_the_plain_one(
    config: LinkerConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    answers = iter([extracted("plain text"), extracted("x")])
    monkeypatch.setattr(extract, "extract_html", html_stub(lambda: next(answers)))
    monkeypatch.setattr(extract, "looks_script_rendered", script_stub(lambda: True))
    instance, _, _ = make(config, reply())
    assert (await instance.process(link(), final_attempt=False)).text == "plain text"


async def test_a_pdf_goes_through_the_pdf_reader(
    config: LinkerConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    seen: list[tuple[bytes, int]] = []

    def read(body: bytes, max_chars: int) -> extract.Extracted:
        seen.append((body, max_chars))
        return extract.Extracted(title="Doc", text="pdf text", lang="en", extractor="pypdf")

    monkeypatch.setattr(extract, "extract_pdf", read)
    instance, _, _ = make(
        config, reply(b"%PDF-1.4 ...", "application/pdf", "https://example.org/a.pdf")
    )
    result = await instance.process(link("https://example.org/a.pdf"), final_attempt=False)
    assert seen == [(b"%PDF-1.4 ...", config.max_text_chars)]
    assert (result.status, result.extractor, result.content_type, result.text) == (
        "ok",
        "pypdf",
        "application/pdf",
        "pdf text",
    )


async def test_an_unreadable_pdf_is_an_unsupported_result(config: LinkerConfig) -> None:
    instance, _, _ = make(config, reply(b"garbage", "application/pdf"))
    result = await instance.process(link(), final_attempt=False)
    assert result.status == "unsupported"


async def test_a_video_link_goes_to_the_video_reader_not_the_fetcher(
    config: LinkerConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    async def read(url: str, host: str, port: int, fetcher: Any, max_chars: int) -> video.VideoText:
        assert (host, port, max_chars) == ("www.youtube.com", 443, config.max_text_chars)
        return video.VideoText(title="V", text="channel and subtitles", lang="es")

    monkeypatch.setattr(video, "read_video", read)
    instance, fetcher, _ = make(config, reply())
    result = await instance.process(
        link("https://www.youtube.com/watch?v=abc&utm_source=x"), final_attempt=False
    )
    assert (result.status, result.extractor, result.content_type, result.lang) == (
        "ok",
        "yt-dlp",
        "video",
        "es",
    )
    assert fetcher.calls == []


async def test_a_video_reader_failure_is_classified_like_any_other(
    config: LinkerConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    async def read(*args: Any, **kwargs: Any) -> video.VideoText:
        raise PermanentError("the video is unavailable")

    monkeypatch.setattr(video, "read_video", read)
    instance, _, _ = make(config, reply())
    result = await instance.process(link("https://youtu.be/abc"), final_attempt=False)
    assert (result.status, result.error) == ("error", "the video is unavailable")


def test_the_gate_lets_html_and_pdf_through_and_names_the_rest() -> None:
    ok = httpx.Response(200, headers={"content-type": "text/html; charset=utf-8"})
    processor._gate(ok)
    processor._gate(httpx.Response(200, headers={"content-type": "application/pdf"}))
    with pytest.raises(Unsupported, match="image/png"):
        processor._gate(httpx.Response(200, headers={"content-type": "image/png"}))
    with pytest.raises(HttpFailure) as caught:
        processor._gate(httpx.Response(502))
    assert caught.value.transient


async def test_logs_carry_the_hash_and_the_domain_and_never_the_url_or_the_page(
    config: LinkerConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(extract, "extract_html", html_stub(lambda: extracted(SECRET_TEXT * 20)))
    monkeypatch.setattr(extract, "looks_script_rendered", script_stub(lambda: False))
    event = link("https://example.org/private/path?token=SECRETQUERY&x=1")
    allowed = {"event", "log_level", "url_hash", "domain", "status", "took_ms", "reason"}
    with structlog.testing.capture_logs() as captured:
        ok, _, _ = make(config, reply())
        await ok.process(event, final_attempt=False)
        failing, _, _ = make(config, HttpFailure(503))
        with pytest.raises(Transient):
            await failing.process(event, final_attempt=False)
        blocked, _, _ = make(config, Blocked("the host resolves to a non-public address"))
        await blocked.process(event, final_attempt=False)
    assert captured, "something was logged"
    rendered = str(captured)
    for forbidden in ["SECRETQUERY", "/private/path", SECRET_TEXT, "token="]:
        assert forbidden not in rendered, forbidden
    for entry in captured:
        assert set(entry) <= allowed, set(entry) - allowed
        if "url_hash" in entry:
            assert entry["url_hash"] == event.url_hash


async def test_error_texts_in_results_never_hold_the_address(config: LinkerConfig) -> None:
    for problem in [
        Blocked("the host resolves to a non-public address"),
        PermanentError("the TLS certificate was not accepted"),
        TooLarge("the page is larger than the limit"),
    ]:
        instance, _, _ = make(config, problem)
        result = await instance.process(
            link("https://example.org/p?token=SECRETQUERY"), final_attempt=False
        )
        assert "SECRETQUERY" not in (result.error or "")
        assert "example.org" not in (result.error or "")


def test_the_result_model_is_complete_for_the_indexer(config: LinkerConfig) -> None:
    result = LinkResult(
        url_hash="h",
        url="https://a.example/",
        domain="a.example",
        status="ok",
        fetched_at=utc_now(),
    )
    assert set(result.model_dump()) >= {
        "url_hash",
        "url",
        "final_url",
        "domain",
        "status",
        "content_type",
        "title",
        "text",
        "lang",
        "fetched_at",
        "extractor",
        "error",
    }
