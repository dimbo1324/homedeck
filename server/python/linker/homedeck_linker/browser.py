"""One shared headless Chromium for pages that only show their text after a script runs.

The browser opens no connection of its own. Every request a page makes is intercepted and
answered by the guarded `SafeFetcher`, so the SSRF checks and the address pinning apply to
scripts, XHR and redirects exactly as they do to the first request. Anything the interception
cannot see is shut off in depth: WebSockets are refused, name resolution is empty, and the only
proxy is one that does not exist.
"""

import asyncio
import contextlib
from typing import Any

from playwright.async_api import (
    Browser,
    BrowserContext,
    Playwright,
    Request,
    Route,
    WebSocketRoute,
    async_playwright,
)
from playwright.async_api import Error as PlaywrightError

from homedeck_common.logging import get_logger
from homedeck_linker import USER_AGENT
from homedeck_linker.errors import FetchProblem
from homedeck_linker.fetcher import SafeFetcher

log = get_logger(__name__)

PAGE_TIMEOUT_MS = 30_000
IDLE_WAIT_MS = 5_000
MAX_REQUESTS = 60
LAUNCH_TIMEOUT_S = 40.0
ALLOWED_RESOURCES = frozenset({"document", "script", "xhr", "fetch"})
FORWARDED_REQUEST_HEADERS = ("accept", "accept-language")
DROPPED_RESPONSE_HEADERS = frozenset(
    {
        "content-encoding",
        "content-length",
        "transfer-encoding",
        "connection",
        "keep-alive",
        "set-cookie",
        "set-cookie2",
        "strict-transport-security",
    }
)
LAUNCH_ARGS = (
    "--host-resolver-rules=MAP * ~NOTFOUND",
    "--proxy-bypass-list=<-loopback>",
    "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
    "--disable-background-networking",
    "--disable-component-update",
    "--no-sandbox",
)


class BrowserUnavailable(Exception):  # noqa: N818
    pass


class _PageBudget:
    """What one page may ask for: a number of requests and an amount of bytes."""

    def __init__(self, max_bytes: int) -> None:
        self.requests = 0
        self.bytes_left = max_bytes * 3


class Renderer:
    def __init__(self, fetcher: SafeFetcher, concurrency: int = 2) -> None:
        self._fetcher = fetcher
        self._pages = asyncio.Semaphore(concurrency)
        self._start_lock = asyncio.Lock()
        self._playwright: Playwright | None = None
        self._browser: Browser | None = None

    async def ensure(self) -> Browser:
        async with self._start_lock:
            if self._browser is not None and self._browser.is_connected():
                return self._browser
            await self._stop()
            try:
                async with asyncio.timeout(LAUNCH_TIMEOUT_S):
                    self._playwright = await async_playwright().start()
                    self._browser = await self._playwright.chromium.launch(
                        headless=True,
                        args=list(LAUNCH_ARGS),
                        proxy={"server": "http://127.0.0.1:9", "bypass": "<-loopback>"},
                    )
            except (PlaywrightError, TimeoutError, OSError) as error:
                await self._stop()
                raise BrowserUnavailable(type(error).__name__) from error
            return self._browser

    async def readiness(self) -> str | None:
        """For `/readyz`: `None` when a browser is up or can be started."""
        try:
            await self.ensure()
        except BrowserUnavailable as error:
            return f"browser: {error}"
        return None

    async def close(self) -> None:
        async with self._start_lock:
            await self._stop()

    async def _stop(self) -> None:
        browser, playwright = self._browser, self._playwright
        self._browser = self._playwright = None
        with contextlib.suppress(PlaywrightError, OSError, TimeoutError):
            if browser is not None:
                await browser.close()
        with contextlib.suppress(PlaywrightError, OSError, TimeoutError):
            if playwright is not None:
                await playwright.stop()

    async def render(self, url: str) -> tuple[str, str | None]:
        """The HTML of `url` after its scripts ran, and its title."""
        browser = await self.ensure()
        async with self._pages:
            context = await browser.new_context(
                java_script_enabled=True,
                accept_downloads=False,
                service_workers="block",
                user_agent=USER_AGENT,
                ignore_https_errors=False,
                locale="en-US",
            )
            try:
                return await self._load(context, url)
            finally:
                with contextlib.suppress(PlaywrightError, OSError, TimeoutError):
                    await context.close()

    async def _load(self, context: BrowserContext, url: str) -> tuple[str, str | None]:
        budget = _PageBudget(self._fetcher.config.max_bytes)

        async def handle(route: Route, request: Request) -> None:
            await self._serve(route, request, budget)

        async def refuse_socket(socket: WebSocketRoute) -> None:
            await socket.close(code=1008, reason="blocked")

        await context.route("**/*", handle)
        await context.route_web_socket("**/*", refuse_socket)
        page = await context.new_page()
        page.set_default_timeout(PAGE_TIMEOUT_MS)
        try:
            async with asyncio.timeout(PAGE_TIMEOUT_MS / 1000 + 5):
                await page.goto(url, wait_until="domcontentloaded", timeout=PAGE_TIMEOUT_MS)
                with contextlib.suppress(PlaywrightError):
                    await page.wait_for_load_state("networkidle", timeout=IDLE_WAIT_MS)
                html = await page.content()
                title = await page.title()
        except (PlaywrightError, TimeoutError) as error:
            raise BrowserUnavailable(f"page: {type(error).__name__}") from error
        return html, title or None

    async def _serve(self, route: Route, request: Request, budget: _PageBudget) -> None:
        target = request.url
        if target.startswith("data:"):
            await route.continue_()
            return
        blocked = (
            not target.startswith(("http://", "https://"))
            or request.method != "GET"
            or request.resource_type not in ALLOWED_RESOURCES
            or budget.requests >= MAX_REQUESTS
            or budget.bytes_left <= 0
        )
        if blocked:
            await self._abort(route)
            return
        budget.requests += 1
        headers = {
            name: value
            for name, value in request.headers.items()
            if name.lower() in FORWARDED_REQUEST_HEADERS
        }
        try:
            raw = await self._fetcher.request_once(
                target,
                headers=headers,
                max_bytes=min(budget.bytes_left, self._fetcher.config.max_bytes),
                polite=False,
            )
        except FetchProblem:
            await self._abort(route)
            return
        except Exception:
            log.warning("a page request failed")
            await self._abort(route)
            return
        budget.bytes_left -= len(raw.body)
        answer: dict[str, Any] = {
            "status": raw.status,
            "headers": {
                name: value
                for name, value in raw.headers.items()
                if name.lower() not in DROPPED_RESPONSE_HEADERS
            },
            "body": raw.body,
        }
        with contextlib.suppress(PlaywrightError):
            await route.fulfill(**answer)

    @staticmethod
    async def _abort(route: Route) -> None:
        with contextlib.suppress(PlaywrightError):
            await route.abort("blockedbyclient")
