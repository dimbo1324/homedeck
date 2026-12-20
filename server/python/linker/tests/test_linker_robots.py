# pyright: reportPrivateUsage=false
import asyncio
import time
from types import SimpleNamespace
from typing import Any

import httpx
import pytest

from homedeck_linker import robots
from homedeck_linker.errors import Blocked, Skipped, TransientError
from homedeck_linker.fetcher import RawResponse
from homedeck_linker.robots import Robots


def reply(status: int, text: str = "", url: str = "http://example.org/robots.txt") -> RawResponse:
    return RawResponse(status=status, headers=httpx.Headers({}), body=text.encode(), url=url)


class FakeFetcher:
    def __init__(self, outcome: Any) -> None:
        self.outcome = outcome
        self.calls: list[tuple[str, dict[str, Any]]] = []

    async def get_following(self, url: str, **kwargs: Any) -> RawResponse:
        self.calls.append((url, kwargs))
        await asyncio.sleep(0)
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


def checker(outcome: Any) -> tuple[Robots, FakeFetcher]:
    fetcher = FakeFetcher(outcome)
    return Robots(fetcher), fetcher  # pyright: ignore[reportArgumentType]


async def test_a_disallowed_path_is_skipped_and_the_rest_is_allowed() -> None:
    gate, _ = checker(reply(200, "User-agent: *\nDisallow: /private\n"))
    with pytest.raises(Skipped):
        await gate.check("http://example.org/private/page")
    await gate.check("http://example.org/public")


async def test_a_group_for_our_own_name_wins_over_the_wildcard() -> None:
    gate, _ = checker(
        reply(200, "User-agent: HomeDeckLinker\nDisallow: /\n\nUser-agent: *\nAllow: /\n")
    )
    with pytest.raises(Skipped):
        await gate.check("http://example.org/anything")


async def test_another_crawlers_rules_do_not_bind_us() -> None:
    gate, _ = checker(reply(200, "User-agent: SomeoneElse\nDisallow: /\n"))
    await gate.check("http://example.org/anything")


@pytest.mark.parametrize("status", [404, 410, 401, 403])
async def test_a_missing_or_forbidden_file_allows_everything(status: int) -> None:
    gate, _ = checker(reply(status))
    await gate.check("http://example.org/anything")


async def test_a_server_error_allows_but_is_remembered_only_briefly(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    gate, fetcher = checker(reply(503))
    await gate.check("http://example.org/a")
    expiry, parser = gate._cache["http://example.org"]
    assert parser is None
    assert expiry - time.monotonic() <= robots.FAILURE_TTL_S + 1
    now = time.monotonic()
    monkeypatch.setattr(
        robots, "time", SimpleNamespace(monotonic=lambda: now + robots.FAILURE_TTL_S + 5)
    )
    await gate.check("http://example.org/a")
    assert len(fetcher.calls) == 2


async def test_a_found_file_is_remembered_for_an_hour(monkeypatch: pytest.MonkeyPatch) -> None:
    gate, fetcher = checker(reply(200, "User-agent: *\nDisallow:\n"))
    await gate.check("http://example.org/a")
    await gate.check("http://example.org/b")
    assert len(fetcher.calls) == 1
    now = time.monotonic()
    monkeypatch.setattr(robots, "time", SimpleNamespace(monotonic=lambda: now + robots.TTL_S + 1))
    await gate.check("http://example.org/c")
    assert len(fetcher.calls) == 2


@pytest.mark.parametrize("problem", [TransientError("down")])
async def test_a_file_that_cannot_be_fetched_allows_the_page(problem: Exception) -> None:
    gate, _ = checker(problem)
    await gate.check("http://example.org/a")


async def test_a_blocked_robots_host_blocks_the_page() -> None:
    gate, _ = checker(Blocked("not public"))
    with pytest.raises(Blocked):
        await gate.check("http://example.org/a")


async def test_the_robots_file_is_fetched_from_the_origin_with_small_limits() -> None:
    gate, fetcher = checker(reply(404))
    await gate.check("https://example.org:8443/deep/page?x=1")
    url, kwargs = fetcher.calls[0]
    assert url == "https://example.org:8443/robots.txt"
    assert kwargs == {"max_redirects": robots.MAX_REDIRECTS, "max_bytes": robots.MAX_BYTES}


async def test_origins_are_cached_separately() -> None:
    gate, fetcher = checker(reply(404))
    for url in [
        "http://example.org/a",
        "https://example.org/a",
        "http://example.org:8080/a",
        "http://other.example/a",
    ]:
        await gate.check(url)
    assert len(fetcher.calls) == 4


async def test_simultaneous_checks_of_one_origin_fetch_once() -> None:
    gate, fetcher = checker(reply(200, "User-agent: *\nDisallow: /x\n"))
    await asyncio.gather(*(gate.check(f"http://example.org/{n}") for n in range(8)))
    assert len(fetcher.calls) == 1


async def test_the_cache_is_emptied_when_it_grows_past_its_cap(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(robots, "MAX_ENTRIES", 2)
    gate, _ = checker(reply(404))
    for host in ["a", "b", "c"]:
        await gate.check(f"http://{host}.example/")
    assert len(gate._cache) == 1


async def test_a_file_with_bad_bytes_is_still_parsed() -> None:
    gate, _ = RobotsWithBytes()
    with pytest.raises(Skipped):
        await gate.check("http://example.org/no")


def RobotsWithBytes() -> tuple[Robots, FakeFetcher]:
    response = RawResponse(
        200,
        httpx.Headers({}),
        b"User-agent: *\nDisallow: /no\n\xff\xfe junk\n",
        "http://example.org/robots.txt",
    )
    return checker(response)
