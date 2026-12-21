"""One link, from `link.found` to a `LinkResult`.

Outcomes that are an answer (blocked, too large, a 404) become a result with their status;
what may succeed later (a timeout, a 503) is raised as `Transient` for the consumer's backoff,
unless this is the last delivery, when it is recorded as a result instead.
"""

import asyncio
import time
from urllib.parse import urlsplit

import httpx

from homedeck_common import urls
from homedeck_common.events import LinkFound, LinkResult, utc_now
from homedeck_common.logging import get_logger, note, process, skipped
from homedeck_common.settings import LinkerConfig
from homedeck_linker import extract, video
from homedeck_linker.browser import BrowserUnavailable, Renderer
from homedeck_linker.errors import (
    FetchProblem,
    HttpFailure,
    PermanentError,
    Skipped,
    TransientError,
    Unsupported,
)
from homedeck_linker.fetcher import RawResponse, SafeFetcher
from homedeck_linker.robots import Robots

log = get_logger(__name__)

HTML_TYPES = frozenset({"text/html", "application/xhtml+xml"})
PDF_TYPE = "application/pdf"


class Transient(Exception):  # noqa: N818
    """Raised out of `process` when the job should be retried later."""

    log_outcome = "retry"


def _gate(response: httpx.Response) -> None:
    """Looks at the headers before the body is read: errors, and types nobody wants."""
    status = response.status_code
    if status >= 400:
        raise HttpFailure(status)
    if status != 200:
        raise PermanentError("the server answered without a page")
    declared = (response.headers.get("content-type") or "").split(";", 1)[0].strip().lower()
    if declared not in HTML_TYPES and declared != PDF_TYPE:
        raise Unsupported(declared[:60] or "no content type")


def _kind(result: LinkResult) -> str:
    if result.content_type == "video":
        return "video"
    return "pdf" if result.content_type == PDF_TYPE else "page"


class Processor:
    def __init__(
        self, config: LinkerConfig, fetcher: SafeFetcher, robots: Robots, renderer: Renderer
    ) -> None:
        self._config = config
        self._fetcher = fetcher
        self._robots = robots
        self._renderer = renderer

    async def process(self, link: LinkFound, final_attempt: bool) -> LinkResult:
        async with process("linker.link", url_hash=link.url_hash, final_attempt=final_attempt):
            return await self._process(link, final_attempt)

    async def _process(self, link: LinkFound, final_attempt: bool) -> LinkResult:
        started = time.monotonic()
        normalized = urls.normalize(link.url)
        host = urls.domain(normalized) if normalized else None
        base = LinkResult(
            url_hash=link.url_hash,
            url=normalized or link.url,
            domain=host or "",
            status="error",
            fetched_at=utc_now(),
        )
        try:
            result = await self._read(base, normalized)
        except FetchProblem as problem:
            if (
                isinstance(problem, HttpFailure | TransientError)
                and self._is_transient(problem)
                and not final_attempt
            ):
                log.info(
                    "will retry", url_hash=link.url_hash, domain=base.domain, reason=problem.status
                )
                raise Transient(problem.reason) from problem
            result = base.model_copy(update={"status": problem.status, "error": problem.reason})
        note("domain", result.domain)
        note("status", result.status)
        note("chars", len(result.text or ""))
        note("kind", _kind(result))
        note("took_ms", int((time.monotonic() - started) * 1000))
        if result.status == "skipped":
            skipped()
        return result

    @staticmethod
    def _is_transient(problem: FetchProblem) -> bool:
        return isinstance(problem, TransientError) or (
            isinstance(problem, HttpFailure) and problem.transient
        )

    async def _read(self, base: LinkResult, normalized: str | None) -> LinkResult:
        if normalized is None:
            raise Skipped("not an http(s) address")
        if urls.is_telegram(normalized):
            raise Skipped("Telegram links are not fetched")
        parts = urlsplit(normalized)
        host = (parts.hostname or "").lower()
        port = parts.port or (443 if parts.scheme == "https" else 80)
        max_chars = self._config.max_text_chars

        if video.is_video_url(host):
            clip = await video.read_video(normalized, host, port, self._fetcher, max_chars)
            return base.model_copy(
                update={
                    "status": "ok",
                    "final_url": normalized,
                    "title": clip.title,
                    "text": clip.text or None,
                    "lang": clip.lang,
                    "extractor": "yt-dlp",
                    "content_type": "video",
                }
            )

        async with process("linker.fetch", level="debug"):
            response = await self._fetcher.get_following(
                normalized, gate=_gate, before_hop=self._robots.check
            )
        final = urls.normalize(response.url) or response.url
        found = base.model_copy(update={"final_url": final, "content_type": response.content_type})
        if response.content_type == PDF_TYPE:
            async with process("linker.extract", level="debug", kind="pdf"):
                document = await asyncio.to_thread(extract.extract_pdf, response.body, max_chars)
            return self._with_text(found, document)
        return await self._from_html(found, response, max_chars)

    async def _from_html(
        self, found: LinkResult, response: RawResponse, max_chars: int
    ) -> LinkResult:
        async with process("linker.extract", level="debug", kind="page"):
            first = await asyncio.to_thread(
                extract.extract_html, response.body, response.url, max_chars
            )
        threshold = self._config.js_fallback_below_chars
        if (first is None or len(first.text) < threshold) and extract.looks_script_rendered(
            response.body
        ):
            rendered = await self._render(response.url, max_chars)
            if rendered is not None and (first is None or len(rendered.text) > len(first.text)):
                first = rendered
        if first is None:
            return found.model_copy(update={"status": "ok", "error": "no readable text"})
        return self._with_text(found, first)

    async def _render(self, url: str, max_chars: int) -> extract.Extracted | None:
        try:
            async with process("linker.browser", level="debug"):
                html, title = await self._renderer.render(url)
        except BrowserUnavailable as error:
            log.warning("the browser fallback failed", reason=str(error))
            return None
        document = await asyncio.to_thread(extract.extract_html, html, url, max_chars)
        if document is None:
            return None
        return extract.Extracted(
            title=document.title or title,
            text=document.text,
            lang=document.lang,
            extractor="trafilatura+playwright",
        )

    @staticmethod
    def _with_text(found: LinkResult, document: extract.Extracted) -> LinkResult:
        return found.model_copy(
            update={
                "status": "ok",
                "title": document.title,
                "text": document.text,
                "lang": document.lang,
                "extractor": document.extractor,
            }
        )
