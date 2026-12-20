"""Telegraph (telegra.ph): the full version of a long digest. One account is created once
through `createAccount`; its access token lives only in Valkey and is never logged."""

import json
from typing import Any, Final, cast

import httpx
from redis.asyncio import Redis

from homedeck_common.errors import CommonError
from homedeck_common.logging import get_logger

API: Final = "https://api.telegra.ph"
TOKEN_KEY: Final = "bot:telegraph:token"  # noqa: S105
MAX_CONTENT_BYTES: Final = 60_000
TITLE_LIMIT: Final = 256

log = get_logger(__name__)


class TelegraphError(CommonError):
    def __init__(self, code: str) -> None:
        super().__init__(f"telegraph: {code}")
        self.code = code


class TelegraphClient:
    def __init__(self, redis: Redis, http: httpx.AsyncClient) -> None:
        self._redis = redis
        self._http = http

    async def _call(self, method: str, data: dict[str, str]) -> dict[str, object]:
        try:
            response = await self._http.post(f"{API}/{method}", data=data, timeout=30.0)
            body: Any = response.json()
        except httpx.HTTPError as error:
            raise TelegraphError(f"unreachable ({type(error).__name__})") from error
        except ValueError as error:
            raise TelegraphError("unreadable reply") from error
        if not isinstance(body, dict):
            raise TelegraphError("rejected")
        reply = cast("dict[str, Any]", body)
        if reply.get("ok") is not True:
            raise TelegraphError(str(reply.get("error") or "rejected"))
        result = reply.get("result")
        return cast("dict[str, object]", result) if isinstance(result, dict) else {}

    async def _token(self) -> str:
        existing = await self._redis.get(TOKEN_KEY)
        if existing:
            return str(existing)
        account = await self._call(
            "createAccount", {"short_name": "HomeDeck", "author_name": "HomeDeck"}
        )
        token = account.get("access_token")
        if not isinstance(token, str) or not token:
            raise TelegraphError("no token in createAccount reply")
        if not await self._redis.set(TOKEN_KEY, token, nx=True):
            stored = await self._redis.get(TOKEN_KEY)
            if stored:
                return str(stored)
        log.info("Telegraph account created")
        return token

    async def create_page(self, title: str, nodes: object) -> str:
        """Creates a page and returns its URL. `CONTENT_TOO_BIG` means the caller should post
        the parts to the channel instead."""
        content = json.dumps(nodes, ensure_ascii=False)
        if len(content.encode("utf-8")) > MAX_CONTENT_BYTES:
            raise TelegraphError("CONTENT_TOO_BIG")
        token = await self._token()
        page = await self._call(
            "createPage",
            {
                "access_token": token,
                "title": title[:TITLE_LIMIT] or "Дайджест",
                "content": content,
                "return_content": "false",
            },
        )
        url = page.get("url")
        if not isinstance(url, str) or not url.startswith("https://telegra.ph/"):
            raise TelegraphError("no page url in createPage reply")
        return url
