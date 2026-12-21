"""Access: only `owner.telegram_ids` from `server.toml` reach a handler. Anyone else gets
silence, and one audit record per minute per person (spec §6.12)."""

from collections.abc import Awaitable, Callable
from typing import Any

from aiogram import BaseMiddleware
from aiogram.types import TelegramObject, Update, User
from redis.asyncio import Redis

from homedeck_bot import texts
from homedeck_common.api import AuditRecord
from homedeck_common.clients import ControlApiClient
from homedeck_common.errors import ApiError
from homedeck_common.logging import get_logger

log = get_logger(__name__)
AUDIT_THROTTLE_S = 60


def update_user(update: Update) -> User | None:
    if update.message is not None:
        return update.message.from_user
    if update.callback_query is not None:
        return update.callback_query.from_user
    return None


class OwnerOnlyMiddleware(BaseMiddleware):
    def __init__(self, owners: frozenset[int], control: ControlApiClient, redis: Redis) -> None:
        self._owners = owners
        self._control = control
        self._redis = redis

    async def __call__(
        self,
        handler: Callable[[TelegramObject, dict[str, Any]], Awaitable[Any]],
        event: TelegramObject,
        data: dict[str, Any],
    ) -> Any:
        if not isinstance(event, Update):
            return None
        user = update_user(event)
        if user is None or user.is_bot:
            return None
        if user.id in self._owners:
            return await handler(event, data)
        await self._audit_stranger(user.id)
        return None

    async def _audit_stranger(self, user_id: int) -> None:
        log.info("ignored a stranger", user_id=user_id)
        first = await self._redis.set(f"bot:stranger:{user_id}", "1", ex=AUDIT_THROTTLE_S, nx=True)
        if not first:
            return
        record = AuditRecord(
            action=texts.STRANGER_ACTION, params={"user_id": user_id}, result="ignored"
        )
        try:
            await self._control.for_actor(f"tg:{user_id}").audit(record)
        except ApiError as error:
            log.warning("could not audit a stranger", reason=error.code)
