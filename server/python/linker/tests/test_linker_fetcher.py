# pyright: reportPrivateUsage=false
import gzip
from collections.abc import AsyncIterator
from typing import Any

import httpx
import pytest
import respx

from homedeck_common.settings import LinkerConfig
from homedeck_linker.errors import (
    Blocked,
    HttpFailure,
    PermanentError,
    Skipped,
    TooLarge,
    TransientError,
    Unsupported,
)
from homedeck_linker.fetcher import SafeFetcher
from homedeck_linker.limiter import DomainLimiter
from homedeck_linker.processor import _gate

PUBLIC = "93.184.216.34"
OTHER = "151.101.1.69"
HTML = {"content-type": "text/html; charset=utf-8"}


@pytest.fixture
async def fetcher(config: LinkerConfig) -> AsyncIterator[SafeFetcher]:
    instance = SafeFetcher(config, DomainLimiter(0.0))
    yield instance
    await instance.close()


@pytest.fixture(autouse=True)
def names(dns: Any) -> None:
    dns(
        {
            "example.org": [PUBLIC],
            "other.example": [OTHER],
            "two.example": [PUBLIC, OTHER],
            "evil.example": ["10.0.0.5"],
            "rebind.example": [PUBLIC, "127.0.0.1"],
            "metadata.example": ["169.254.169.254"],
        }
    )


async def test_the_request_goes_to_the_vetted_address_with_the_original_host_and_server_name(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    seen: list[httpx.Request] = []

    def answer(request: httpx.Request) -> httpx.Response:
        seen.append(request)
        return httpx.Response(200, headers=HTML, content=b"<p>hi</p>")

    respx_mock.route(host=PUBLIC).mock(side_effect=answer)
    response = await fetcher.request_once("https://example.org/page?a=1")
    assert response.status == 200
    assert response.body == b"<p>hi</p>"
    request = seen[0]
    assert request.url.host == PUBLIC
    assert request.headers["host"] == "example.org"
    assert request.extensions.get("sni_hostname") == "example.org"
    assert request.url.path == "/page"
    assert request.url.query == b"a=1"
    assert request.headers["user-agent"].startswith("HomeDeckLinker/")


async def test_a_non_default_port_stays_in_the_host_header(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    route = respx_mock.route(host=PUBLIC, port=8443).mock(
        return_value=httpx.Response(200, headers=HTML, content=b"x")
    )
    await fetcher.request_once("https://example.org:8443/")
    assert route.calls.last.request.headers["host"] == "example.org:8443"


async def test_a_disallowed_port_is_blocked_before_connecting(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    route = respx_mock.route().mock(return_value=httpx.Response(200))
    with pytest.raises(Blocked):
        await fetcher.request_once("http://example.org:6379/")
    assert not route.called


@pytest.mark.parametrize(
    "url",
    [
        "ftp://example.org/x",
        "file:///etc/passwd",
        "gopher://example.org",
        "javascript:alert(1)",
        "data:text/html,hi",
    ],
)
async def test_only_http_and_https_are_fetched(fetcher: SafeFetcher, url: str) -> None:
    with pytest.raises(Blocked):
        await fetcher.request_once(url)


@pytest.mark.parametrize("url", ["http://user:pw@example.org/", "http://user@example.org/"])
async def test_credentials_in_a_url_are_refused(fetcher: SafeFetcher, url: str) -> None:
    with pytest.raises(Blocked):
        await fetcher.request_once(url)


@pytest.mark.parametrize(
    "host",
    ["evil.example", "rebind.example", "metadata.example", "127.0.0.1", "169.254.169.254", "[::1]"],
)
async def test_a_target_that_is_or_resolves_to_a_private_address_is_never_contacted(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher, host: str
) -> None:
    route = respx_mock.route().mock(
        return_value=httpx.Response(200, headers=HTML, content=b"secret")
    )
    with pytest.raises(Blocked):
        await fetcher.request_once(f"http://{host}/")
    assert not route.called


async def test_a_redirect_to_a_private_address_is_blocked_on_the_hop_and_never_followed(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(302, headers={"location": "http://evil.example/admin"})
    )
    private = respx_mock.route(host="10.0.0.5").mock(
        return_value=httpx.Response(200, content=b"internal")
    )
    with pytest.raises(Blocked):
        await fetcher.get_following("http://example.org/start")
    assert not private.called


@pytest.mark.parametrize(
    "target",
    [
        "http://127.0.0.1:8080/",
        "http://169.254.169.254/latest/meta-data/",
        "file:///etc/passwd",
        "http://[::1]/",
        "ftp://example.org/x",
    ],
)
async def test_a_redirect_to_a_literal_or_a_bad_scheme_is_blocked(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher, target: str
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(301, headers={"location": target})
    )
    with pytest.raises(Blocked):
        await fetcher.get_following("http://example.org/start")


async def test_a_relative_redirect_is_followed_and_the_final_address_is_reported(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.get(host=PUBLIC, path="/a").mock(
        return_value=httpx.Response(302, headers={"location": "/b?x=1"})
    )
    respx_mock.get(host=PUBLIC, path="/b").mock(
        return_value=httpx.Response(200, headers=HTML, content=b"done")
    )
    response = await fetcher.get_following("http://example.org/a")
    assert response.body == b"done"
    assert response.url == "http://example.org/b?x=1"


async def test_a_redirect_to_another_host_is_resolved_and_pinned_anew(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(307, headers={"location": "https://other.example/x"})
    )
    second = respx_mock.route(host=OTHER).mock(
        return_value=httpx.Response(200, headers=HTML, content=b"ok")
    )
    response = await fetcher.get_following("http://example.org/")
    assert response.body == b"ok"
    assert second.calls.last.request.headers["host"] == "other.example"
    assert second.calls.last.request.extensions.get("sni_hostname") == "other.example"


async def test_the_redirect_chain_is_cut_at_the_limit(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(302, headers={"location": "/again"})
    )
    with pytest.raises(PermanentError, match="too many redirects"):
        await fetcher.get_following("http://example.org/")


async def test_exactly_the_allowed_number_of_redirects_is_followed(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.get(host=PUBLIC, path="/").mock(
        return_value=httpx.Response(302, headers={"location": "/1"})
    )
    respx_mock.get(host=PUBLIC, path="/1").mock(
        return_value=httpx.Response(302, headers={"location": "/2"})
    )
    respx_mock.get(host=PUBLIC, path="/2").mock(
        return_value=httpx.Response(302, headers={"location": "/3"})
    )
    respx_mock.get(host=PUBLIC, path="/3").mock(
        return_value=httpx.Response(200, headers=HTML, content=b"end")
    )
    assert (await fetcher.get_following("http://example.org/")).body == b"end"


async def test_a_redirect_without_a_location_is_returned_as_it_is(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(return_value=httpx.Response(302))
    assert (await fetcher.get_following("http://example.org/")).status == 302


async def test_a_declared_size_over_the_limit_is_refused_before_the_body_is_read(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(
            200, headers={**HTML, "content-length": "999999"}, content=b"x" * 10
        )
    )
    with pytest.raises(TooLarge):
        await fetcher.request_once("http://example.org/")


async def test_a_body_that_outgrows_the_limit_while_streaming_is_refused(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    async def chunks() -> AsyncIterator[bytes]:
        for _ in range(100):
            yield b"x" * 100

    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(200, headers=HTML, content=chunks())
    )
    with pytest.raises(TooLarge):
        await fetcher.request_once("http://example.org/")


async def test_a_body_exactly_at_the_limit_is_accepted(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher, config: LinkerConfig
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(200, headers=HTML, content=b"x" * config.max_bytes)
    )
    assert len((await fetcher.request_once("http://example.org/")).body) == config.max_bytes


async def test_a_compressed_body_is_limited_by_what_it_expands_to(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    bomb = gzip.compress(b"a" * 1_000_000)
    assert len(bomb) < 2000
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(200, headers={**HTML, "content-encoding": "gzip"}, content=bomb)
    )
    with pytest.raises(TooLarge):
        await fetcher.request_once("http://example.org/")


async def test_the_size_cap_can_be_set_per_call(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(return_value=httpx.Response(200, content=b"x" * 50))
    with pytest.raises(TooLarge):
        await fetcher.request_once("http://example.org/", max_bytes=10)


@pytest.mark.parametrize(
    "content_type",
    [
        "text/html",
        "text/html; charset=windows-1251",
        "application/xhtml+xml",
        "application/pdf",
        "TEXT/HTML",
    ],
)
async def test_html_and_pdf_pass_the_content_type_gate(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher, content_type: str
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(200, headers={"content-type": content_type}, content=b"x")
    )
    assert (await fetcher.request_once("http://example.org/", gate=_gate)).status == 200


@pytest.mark.parametrize(
    "content_type",
    [
        "text/plain",
        "image/png",
        "application/zip",
        "application/json",
        "video/mp4",
        "application/octet-stream",
    ],
)
async def test_other_types_are_unsupported_and_their_body_is_not_read(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher, content_type: str
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(200, headers={"content-type": content_type}, content=b"x")
    )
    with pytest.raises(Unsupported):
        await fetcher.request_once("http://example.org/", gate=_gate)


async def test_a_response_without_a_content_type_is_unsupported(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(return_value=httpx.Response(200, content=b"x"))
    with pytest.raises(Unsupported):
        await fetcher.request_once("http://example.org/", gate=_gate)


@pytest.mark.parametrize(
    ("status", "transient"),
    [(404, False), (410, False), (403, False), (429, True), (500, True), (503, True), (401, False)],
)
async def test_error_statuses_carry_their_code_and_whether_they_may_pass(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher, status: int, transient: bool
) -> None:
    respx_mock.route(host=PUBLIC).mock(return_value=httpx.Response(status, headers=HTML))
    with pytest.raises(HttpFailure) as caught:
        await fetcher.request_once("http://example.org/", gate=_gate)
    assert caught.value.status == f"http_{status}"
    assert caught.value.transient is transient


async def test_a_success_that_is_not_a_page_is_a_permanent_error(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(return_value=httpx.Response(204))
    with pytest.raises(PermanentError):
        await fetcher.request_once("http://example.org/", gate=_gate)


async def test_the_next_address_is_tried_when_the_first_refuses(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(side_effect=httpx.ConnectError("refused"))
    respx_mock.route(host=OTHER).mock(
        return_value=httpx.Response(200, headers=HTML, content=b"second")
    )
    assert (await fetcher.request_once("http://two.example/")).body == b"second"


async def test_when_every_address_refuses_the_failure_is_transient(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route().mock(side_effect=httpx.ConnectError("refused"))
    with pytest.raises(TransientError):
        await fetcher.request_once("http://two.example/")


@pytest.mark.parametrize(
    "error",
    [
        httpx.ReadTimeout("slow"),
        httpx.ConnectTimeout("slow"),
        httpx.RemoteProtocolError("bad"),
        httpx.ReadError("reset"),
    ],
)
async def test_network_trouble_is_transient(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher, error: Exception
) -> None:
    respx_mock.route(host=PUBLIC).mock(side_effect=error)
    with pytest.raises(TransientError):
        await fetcher.request_once("http://example.org/")


async def test_a_certificate_problem_is_permanent_and_does_not_name_the_host(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(
        side_effect=httpx.ConnectError("[SSL: CERTIFICATE_VERIFY_FAILED] example.org")
    )
    with pytest.raises(PermanentError) as caught:
        await fetcher.request_once("https://example.org/")
    assert "example.org" not in caught.value.reason


async def test_no_cookie_is_kept_between_requests(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    route = respx_mock.route(host=PUBLIC).mock(
        return_value=httpx.Response(
            200, headers={**HTML, "set-cookie": "session=abc; Path=/"}, content=b"x"
        )
    )
    await fetcher.request_once("http://example.org/")
    await fetcher.request_once("http://example.org/")
    assert "cookie" not in route.calls.last.request.headers


async def test_the_hook_sees_every_hop_and_can_stop_the_chain_before_the_request(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    first = respx_mock.get(host=PUBLIC, path="/a").mock(
        return_value=httpx.Response(302, headers={"location": "http://other.example/b"})
    )
    second = respx_mock.route(host=OTHER).mock(
        return_value=httpx.Response(200, headers=HTML, content=b"x")
    )
    hops: list[str] = []

    async def before(url: str) -> None:
        hops.append(url)
        if "other.example" in url:
            raise Skipped("not allowed")

    with pytest.raises(Skipped):
        await fetcher.get_following("http://example.org/a", before_hop=before)
    assert hops == ["http://example.org/a", "http://other.example/b"]
    assert first.called
    assert not second.called


async def test_a_synchronous_hook_is_also_accepted(
    respx_mock: respx.MockRouter, fetcher: SafeFetcher
) -> None:
    respx_mock.route(host=PUBLIC).mock(return_value=httpx.Response(200, headers=HTML, content=b"x"))
    seen: list[str] = []
    await fetcher.get_following("http://example.org/", before_hop=seen.append)
    assert seen == ["http://example.org/"]


async def test_the_request_limiter_is_asked_for_the_host_once_per_request(
    config: LinkerConfig, respx_mock: respx.MockRouter
) -> None:
    waited: list[str] = []

    class Spy(DomainLimiter):
        async def wait(self, host: str) -> None:
            waited.append(host)

    instance = SafeFetcher(config, Spy(0.0))
    respx_mock.route(host=PUBLIC).mock(return_value=httpx.Response(200, headers=HTML, content=b"x"))
    await instance.request_once("http://Example.org/")
    await instance.request_once("http://example.org/", polite=False)
    await instance.close()
    assert waited == ["example.org"]
