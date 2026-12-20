# pyright: reportPrivateUsage=false
from types import SimpleNamespace
from typing import Any

import httpx
import pytest

from homedeck_linker import browser
from homedeck_linker.browser import BrowserUnavailable, Renderer, _PageBudget
from homedeck_linker.errors import Blocked, TransientError
from homedeck_linker.fetcher import RawResponse


class FakeRoute:
    def __init__(self, request: Any) -> None:
        self.request = request
        self.events: list[tuple[str, Any]] = []

    async def abort(self, code: str) -> None:
        self.events.append(("abort", code))

    async def continue_(self) -> None:
        self.events.append(("continue", None))

    async def fulfill(self, **kwargs: Any) -> None:
        self.events.append(("fulfill", kwargs))


def request(
    url: str, method: str = "GET", kind: str = "document", headers: dict[str, str] | None = None
) -> Any:
    return SimpleNamespace(url=url, method=method, resource_type=kind, headers=headers or {})


class FakeFetcher:
    def __init__(self, outcome: Any) -> None:
        self.config = SimpleNamespace(max_bytes=1000)
        self.outcome = outcome
        self.calls: list[dict[str, Any]] = []

    async def request_once(self, url: str, **kwargs: Any) -> RawResponse:
        self.calls.append({"url": url, **kwargs})
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


def page(
    status: int = 200, headers: dict[str, str] | None = None, body: bytes = b"<p>hi</p>"
) -> RawResponse:
    return RawResponse(status, httpx.Headers(headers or {"content-type": "text/html"}), body, "u")


def renderer(outcome: Any) -> tuple[Renderer, FakeFetcher]:
    fetcher = FakeFetcher(outcome)
    return Renderer(fetcher), fetcher  # pyright: ignore[reportArgumentType]


async def serve(instance: Renderer, req: Any, budget: _PageBudget | None = None) -> FakeRoute:
    route = FakeRoute(req)
    await instance._serve(route, req, budget or _PageBudget(1000))  # pyright: ignore[reportArgumentType]
    return route


async def test_a_page_request_goes_through_the_guarded_fetcher_and_never_out_on_its_own() -> None:
    instance, fetcher = renderer(
        page(
            headers={
                "content-type": "text/html",
                "content-encoding": "gzip",
                "content-length": "9",
                "set-cookie": "a=b",
                "location": "/x",
            }
        )
    )
    route = await serve(
        instance,
        request(
            "https://example.org/app.js",
            kind="script",
            headers={
                "accept": "*/*",
                "cookie": "secret",
                "authorization": "x",
                "accept-language": "es",
            },
        ),
    )
    kind, answer = route.events[0]
    assert kind == "fulfill"
    assert answer["status"] == 200
    assert answer["body"] == b"<p>hi</p>"
    assert {name.lower() for name in answer["headers"]} == {"content-type", "location"}
    call = fetcher.calls[0]
    assert call["headers"] == {"accept": "*/*", "accept-language": "es"}
    assert call["polite"] is False
    assert call["max_bytes"] <= 1000


async def test_a_redirect_is_passed_to_the_browser_which_asks_again_through_the_same_door() -> None:
    instance, _ = renderer(
        page(status=302, headers={"location": "http://other.example/"}, body=b"")
    )
    route = await serve(instance, request("http://example.org/"))
    assert route.events[0][1]["status"] == 302
    assert route.events[0][1]["headers"]["location"] == "http://other.example/"


@pytest.mark.parametrize(
    "url",
    [
        "file:///etc/passwd",
        "ftp://example.org/x",
        "chrome://settings",
        "javascript:alert(1)",
        "blob:https://example.org/1",
        "about:blank",
    ],
)
async def test_schemes_other_than_http_are_aborted(url: str) -> None:
    instance, fetcher = renderer(page())
    route = await serve(instance, request(url))
    assert route.events == [("abort", "blockedbyclient")]
    assert fetcher.calls == []


async def test_data_urls_need_no_network_and_are_let_through() -> None:
    instance, fetcher = renderer(page())
    route = await serve(instance, request("data:text/plain,hello"))
    assert route.events == [("continue", None)]
    assert fetcher.calls == []


@pytest.mark.parametrize("method", ["POST", "PUT", "DELETE", "PATCH"])
async def test_a_page_may_not_write_anywhere(method: str) -> None:
    instance, fetcher = renderer(page())
    route = await serve(instance, request("https://example.org/api", method=method, kind="xhr"))
    assert route.events == [("abort", "blockedbyclient")]
    assert fetcher.calls == []


@pytest.mark.parametrize(
    "kind",
    [
        "image",
        "media",
        "font",
        "stylesheet",
        "websocket",
        "eventsource",
        "manifest",
        "other",
        "ping",
    ],
)
async def test_resources_a_text_reader_does_not_need_are_aborted(kind: str) -> None:
    instance, fetcher = renderer(page())
    route = await serve(instance, request("https://example.org/x", kind=kind))
    assert route.events == [("abort", "blockedbyclient")]
    assert fetcher.calls == []


@pytest.mark.parametrize("kind", ["document", "script", "xhr", "fetch"])
async def test_documents_scripts_and_data_requests_are_served(kind: str) -> None:
    instance, fetcher = renderer(page())
    route = await serve(instance, request("https://example.org/x", kind=kind))
    assert route.events[0][0] == "fulfill"
    assert len(fetcher.calls) == 1


async def test_the_number_of_requests_of_one_page_is_capped() -> None:
    instance, fetcher = renderer(page())
    budget = _PageBudget(1000)
    budget.requests = browser.MAX_REQUESTS
    route = await serve(instance, request("https://example.org/x"), budget)
    assert route.events == [("abort", "blockedbyclient")]
    assert fetcher.calls == []


async def test_the_bytes_of_one_page_are_capped_and_counted() -> None:
    instance, _ = renderer(page(body=b"x" * 400))
    budget = _PageBudget(1000)
    assert budget.bytes_left == 3000
    await serve(instance, request("https://example.org/a"), budget)
    assert budget.requests == 1
    assert budget.bytes_left == 2600
    budget.bytes_left = 0
    route = await serve(instance, request("https://example.org/b"), budget)
    assert route.events == [("abort", "blockedbyclient")]


@pytest.mark.parametrize(
    "problem", [Blocked("private"), TransientError("down"), RuntimeError("boom")]
)
async def test_a_request_the_fetcher_refuses_or_fails_is_aborted(problem: Exception) -> None:
    instance, _ = renderer(problem)
    route = await serve(instance, request("http://10.0.0.5/admin", kind="xhr"))
    assert route.events == [("abort", "blockedbyclient")]


def test_the_browser_is_launched_with_no_name_resolution_and_a_proxy_that_does_not_exist() -> None:
    assert "--host-resolver-rules=MAP * ~NOTFOUND" in browser.LAUNCH_ARGS
    assert "--proxy-bypass-list=<-loopback>" in browser.LAUNCH_ARGS
    assert any(arg.startswith("--force-webrtc-ip-handling-policy") for arg in browser.LAUNCH_ARGS)
    assert browser.PAGE_TIMEOUT_MS == 30_000


def test_nothing_that_could_carry_a_login_is_given_to_the_page_or_back() -> None:
    assert "cookie" not in browser.FORWARDED_REQUEST_HEADERS
    assert {"set-cookie", "content-encoding", "content-length"} <= browser.DROPPED_RESPONSE_HEADERS
    assert not {"image", "media", "font", "stylesheet", "websocket"} & browser.ALLOWED_RESOURCES


async def test_readiness_is_none_when_a_browser_is_up_and_a_reason_when_it_is_not(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    instance, _ = renderer(page())

    async def up() -> Any:
        return object()

    async def down() -> Any:
        raise BrowserUnavailable("TimeoutError")

    monkeypatch.setattr(instance, "ensure", up)
    assert await instance.readiness() is None
    monkeypatch.setattr(instance, "ensure", down)
    assert await instance.readiness() == "browser: TimeoutError"


async def test_closing_a_renderer_that_never_started_is_harmless() -> None:
    instance, _ = renderer(page())
    await instance.close()
    await instance.close()
