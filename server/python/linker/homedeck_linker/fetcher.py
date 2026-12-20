"""The only way the linker reaches the web: every request is vetted by `guard`, sent to the
vetted IP address itself, and redirected by hand.

`Host` and the TLS server name stay the original host, so virtual hosting and certificate
checks work, while the address that was checked is the address that is connected to: a DNS
answer that changes in between is never consulted again.
"""

import asyncio
import ssl
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from http.cookiejar import CookiePolicy
from typing import Any
from urllib.parse import urljoin, urlsplit

import httpx
from homedeck_common.settings import LinkerConfig

from homedeck_linker import USER_AGENT
from homedeck_linker.errors import (
    Blocked,
    FetchProblem,
    PermanentError,
    TooLarge,
    TransientError,
)
from homedeck_linker.guard import resolve_public
from homedeck_linker.limiter import DomainLimiter

REDIRECT_STATUSES = frozenset({301, 302, 303, 307, 308})
DEFAULT_PORTS = {"http": 80, "https": 443}
MAX_ADDRESSES_TRIED = 3

Gate = Callable[[httpx.Response], None]


class _NoCookies(CookiePolicy):
    """The linker keeps no session: a cookie set by one page must not follow it to the next."""

    netscape = True
    rfc2965 = False
    hide_cookie2 = False

    def set_ok(self, cookie: Any, request: Any) -> bool:
        return False

    def return_ok(self, cookie: Any, request: Any) -> bool:
        return False

    def domain_return_ok(self, domain: str, request: Any) -> bool:
        return False

    def path_return_ok(self, path: str, request: Any) -> bool:
        return False


@dataclass(frozen=True, slots=True)
class RawResponse:
    status: int
    headers: httpx.Headers
    body: bytes
    url: str

    @property
    def content_type(self) -> str | None:
        value = self.headers.get("content-type")
        return value.split(";", 1)[0].strip().lower() if value else None

    @property
    def location(self) -> str | None:
        return self.headers.get("location")


class SafeFetcher:
    def __init__(self, config: LinkerConfig, limiter: DomainLimiter) -> None:
        self._config = config
        self._limiter = limiter
        timeout = float(config.timeout_s)
        self._client = httpx.AsyncClient(
            timeout=httpx.Timeout(timeout, connect=min(timeout, 10.0)),
            follow_redirects=False,
            trust_env=False,
            http2=False,
            max_redirects=0,
            headers={"User-Agent": USER_AGENT, "Accept-Language": "ru,es;q=0.8,en;q=0.7"},
            limits=httpx.Limits(max_connections=16, max_keepalive_connections=0),
        )
        self._client.cookies.jar.set_policy(_NoCookies())
        self._deadline = max(timeout * 2.0, 30.0)

    @property
    def config(self) -> LinkerConfig:
        return self._config

    async def close(self) -> None:
        await self._client.aclose()

    async def request_once(
        self,
        url: str,
        *,
        method: str = "GET",
        headers: Mapping[str, str] | None = None,
        max_bytes: int | None = None,
        gate: Gate | None = None,
        polite: bool = True,
    ) -> RawResponse:
        """One request, no redirect followed. `gate` sees the status and headers before the
        body is read and may refuse the response by raising."""
        limit = self._config.max_bytes if max_bytes is None else max_bytes
        parts = urlsplit(url)
        if parts.scheme not in DEFAULT_PORTS:
            raise Blocked("only http and https are fetched")
        if parts.username is not None or parts.password is not None:
            raise Blocked("a URL with credentials is refused")
        host = parts.hostname
        if not host:
            raise PermanentError("the URL has no host")
        try:
            port = parts.port or DEFAULT_PORTS[parts.scheme]
        except ValueError as error:
            raise PermanentError("the URL has a bad port") from error

        addresses = await resolve_public(host, port)
        if polite:
            await self._limiter.wait(host.lower())

        request_headers = dict(headers or {})
        request_headers["Host"] = parts.netloc
        failure: Exception | None = None
        for address in addresses[:MAX_ADDRESSES_TRIED]:
            target = httpx.URL(url).copy_with(host=str(address))
            try:
                async with asyncio.timeout(self._deadline):
                    return await self._send(
                        method, target, url, request_headers, host, limit, gate
                    )
            except (httpx.ConnectError, httpx.ConnectTimeout) as error:
                failure = error
            except TimeoutError as error:
                raise TransientError("the request took too long") from error
        raise _classify(failure) from failure

    async def _send(
        self,
        method: str,
        target: httpx.URL,
        original: str,
        headers: dict[str, str],
        server_name: str,
        limit: int,
        gate: Gate | None,
    ) -> RawResponse:
        try:
            async with self._client.stream(
                method,
                target,
                headers=headers,
                extensions={"sni_hostname": server_name},
            ) as response:
                if gate is not None and response.status_code not in REDIRECT_STATUSES:
                    gate(response)
                declared = response.headers.get("content-length")
                if declared is not None and declared.isdigit() and int(declared) > limit:
                    raise TooLarge("the page is larger than the limit")
                body = bytearray()
                if response.status_code not in REDIRECT_STATUSES and method != "HEAD":
                    async for chunk in response.aiter_bytes():
                        body.extend(chunk)
                        if len(body) > limit:
                            raise TooLarge("the page is larger than the limit")
                return RawResponse(
                    status=response.status_code,
                    headers=response.headers,
                    body=bytes(body),
                    url=original,
                )
        except FetchProblem:
            raise
        except (httpx.ConnectError, httpx.ConnectTimeout):
            raise
        except httpx.HTTPError as error:
            raise _classify(error) from error
        except TimeoutError as error:
            raise TransientError("the request took too long") from error

    async def get_following(
        self,
        url: str,
        *,
        max_redirects: int | None = None,
        max_bytes: int | None = None,
        headers: Mapping[str, str] | None = None,
        gate: Gate | None = None,
        before_hop: Callable[[str], Any] | None = None,
    ) -> RawResponse:
        """GET with the redirects followed by hand: each hop is vetted again, `before_hop`
        (the robots check) sees each URL first, and the chain is cut at `max_redirects`."""
        allowed = self._config.max_redirects if max_redirects is None else max_redirects
        current = url
        for _ in range(allowed + 1):
            if before_hop is not None:
                outcome = before_hop(current)
                if asyncio.iscoroutine(outcome):
                    await outcome
            response = await self.request_once(
                current, headers=headers, max_bytes=max_bytes, gate=gate
            )
            if response.status in REDIRECT_STATUSES and response.location:
                current = urljoin(current, response.location.strip())
                continue
            return RawResponse(response.status, response.headers, response.body, current)
        raise PermanentError("too many redirects")


def _classify(error: Exception | None) -> FetchProblem:
    if error is None:
        return TransientError("the connection failed")
    cause = error.__cause__ or error.__context__
    if isinstance(cause, ssl.SSLError) or "CERTIFICATE" in str(error).upper():
        return PermanentError("the TLS certificate was not accepted")
    if isinstance(error, httpx.TimeoutException):
        return TransientError("the request timed out")
    if isinstance(error, httpx.TooManyRedirects):
        return PermanentError("too many redirects")
    if isinstance(error, httpx.InvalidURL | httpx.UnsupportedProtocol):
        return PermanentError("the URL is not valid")
    return TransientError("the connection failed")
