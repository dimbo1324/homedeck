"""Small Valkey-backed stores: pending confirmations (spec §6.12, 60 s), cached search pages,
remembered questions, conversation ids and the alert collapse."""

import json
from dataclasses import dataclass
from secrets import token_urlsafe
from typing import Any, Final, cast

from redis.asyncio import Redis

from homedeck_common import cache_keys

SEARCH_TTL: Final = 3600
ASK_TTL: Final = 3600
CONVERSATION_TTL: Final = 1800
ALERT_WINDOW: Final = 300


@dataclass(frozen=True, slots=True)
class PendingAction:
    action: str
    user_id: int
    params: dict[str, Any]


class ConfirmationStore:
    """A dangerous action waits behind a button; the token lives `CONFIRMATION_TTL` seconds
    in `confirm:<token>` and can be used once, only by the user it was made for."""

    def __init__(self, redis: Redis) -> None:
        self._redis = redis

    async def create(self, user_id: int, action: str, params: dict[str, Any]) -> str:
        token = token_urlsafe(9)
        body = json.dumps({"action": action, "user_id": user_id, "params": params})
        await self._redis.set(cache_keys.confirmation(token), body, ex=cache_keys.CONFIRMATION_TTL)
        return token

    async def consume(self, token: str, user_id: int) -> PendingAction | None:
        """The pending action, or `None` when it expired, was used or belongs to someone else."""
        key = cache_keys.confirmation(token)
        raw = await self._redis.get(key)
        if raw is None:
            return None
        data = _loads(raw)
        if data is None or data.get("user_id") != user_id:
            return None
        if await self._redis.delete(key) == 0:
            return None
        params = data.get("params")
        return PendingAction(
            action=str(data.get("action", "")),
            user_id=user_id,
            params=cast("dict[str, Any]", params) if isinstance(params, dict) else {},
        )

    async def discard(self, token: str, user_id: int) -> bool:
        return await self.consume(token, user_id) is not None


def _loads(raw: Any) -> dict[str, Any] | None:
    try:
        value = json.loads(raw)
    except (TypeError, ValueError):
        return None
    return cast("dict[str, Any]", value) if isinstance(value, dict) else None


class TokenStore:
    """Short-lived JSON blobs addressed by a token small enough for callback data."""

    def __init__(self, redis: Redis, prefix: str, ttl: int) -> None:
        self._redis = redis
        self._prefix = prefix
        self._ttl = ttl

    async def put(self, value: Any) -> str:
        token = token_urlsafe(6)
        await self._redis.set(f"{self._prefix}:{token}", json.dumps(value), ex=self._ttl)
        return token

    async def get(self, token: str) -> Any | None:
        raw = await self._redis.get(f"{self._prefix}:{token}")
        if raw is None:
            return None
        try:
            return json.loads(raw)
        except (TypeError, ValueError):
            return None


class ConversationStore:
    def __init__(self, redis: Redis) -> None:
        self._redis = redis

    async def get(self, user_id: int) -> str | None:
        value = await self._redis.get(f"bot:conv:{user_id}")
        return None if value is None else str(value.decode() if isinstance(value, bytes) else value)

    async def set(self, user_id: int, conversation_id: str) -> None:
        await self._redis.set(f"bot:conv:{user_id}", conversation_id, ex=CONVERSATION_TTL)

    async def clear(self, user_id: int) -> None:
        await self._redis.delete(f"bot:conv:{user_id}")


class AlertCollapser:
    """Duplicates of the same alert within five minutes are folded into the next message."""

    def __init__(self, redis: Redis) -> None:
        self._redis = redis

    async def admit(self, key: str) -> tuple[bool, int]:
        """`(send, suppressed_since_last)`: whether to send now, and how many repeats were
        swallowed since the previous send."""
        sent = await self._redis.set(f"bot:alert:{key}", "1", ex=ALERT_WINDOW, nx=True)
        if not sent:
            await self._redis.incr(f"bot:alert:count:{key}")
            await self._redis.expire(f"bot:alert:count:{key}", ALERT_WINDOW * 4)
            return False, 0
        raw = await self._redis.getdel(f"bot:alert:count:{key}")
        return True, int(raw) if raw is not None else 0

    async def release(self, key: str) -> None:
        """Forgets an admission whose message could not be delivered, so a retry is sent."""
        await self._redis.delete(f"bot:alert:{key}")
