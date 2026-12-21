"""Which model may see which chat (`privacy.rs`, spec F-LLM-4): when a task touches at least
one chat marked `local_only`, its model is local, whatever the caller asked for.

The check lives here, once. `LlmClient` accepts only a `CheckedAlias`, and the only way to
make one is `check()` (or `CheckedAlias.without_chat_data` for a prompt that holds no chat
data): the constructor demands a module-private token.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from enum import StrEnum
from typing import Any, Final, Protocol

import asyncpg

from homedeck_common.errors import CommonError
from homedeck_common.machine import Machine, current


class PrivacyError(CommonError):
    """A model call was refused, or the check could not be made."""


class LocalModelUnavailableError(PrivacyError):
    """A `local_only` chat is in scope and this machine serves no local model: the task must
    skip, and say so; retrying cannot help."""


class ModelAlias(StrEnum):
    LOCAL_SMALL = "local-small"
    SMART = "smart"
    SMART_LOCAL = "smart-local"
    #: The free cloud chain of small models: what `local-small` becomes on a machine that
    #: serves no local model.
    SMALL = "small"

    @property
    def is_local(self) -> bool:
        return self in (ModelAlias.LOCAL_SMALL, ModelAlias.SMART_LOCAL)

    @property
    def local(self) -> ModelAlias:
        """The local alias of the same size."""
        if self in (ModelAlias.SMART, ModelAlias.SMART_LOCAL):
            return ModelAlias.SMART_LOCAL
        return ModelAlias.LOCAL_SMALL

    @property
    def cloud(self) -> ModelAlias:
        """The cloud alias of the same size."""
        if self in (ModelAlias.SMART, ModelAlias.SMART_LOCAL):
            return ModelAlias.SMART
        return ModelAlias.SMALL


@dataclass(frozen=True, slots=True)
class Scope:
    """The chats a task reads: exactly `chat_ids`, or (`chat_ids is None`) every chat."""

    chat_ids: tuple[int, ...] | None

    @classmethod
    def chats(cls, chat_ids: Sequence[int]) -> Scope:
        return cls(tuple(chat_ids))

    @classmethod
    def all_chats(cls) -> Scope:
        return cls(None)


class LocalOnlyLookup(Protocol):
    async def any_local_only(self, chat_ids: Sequence[int]) -> bool: ...

    async def any_local_only_anywhere(self) -> bool: ...


def local_model_available(machine: Machine | None = None) -> bool:
    """Whether this machine serves a local model (`HOMEDECK_LOCAL_MODEL=on`)."""
    return (machine or current()).local_model


_TOKEN: Final = object()


class CheckedAlias:
    """An alias that passed `check()`. Nothing outside this module holds the token."""

    __slots__ = ("_alias",)

    def __init__(self, alias: ModelAlias, *, _token: object = None) -> None:
        if _token is not _TOKEN:
            raise TypeError("a CheckedAlias is made by privacy.check()")
        self._alias = alias

    @property
    def alias(self) -> ModelAlias:
        return self._alias

    @property
    def value(self) -> str:
        return self._alias.value

    def degraded_for(self, local_model: bool) -> CheckedAlias | None:
        """Whom to ask instead when the spending guard refused a call: the local alias of the
        same size, or, where no local model runs, `small` for `smart`. It needs no new check:
        only a task already allowed to reach the cloud has a cloud alias. None when nothing is
        left below this alias."""
        if self._alias.is_local:
            return None
        if local_model:
            return CheckedAlias(self._alias.local, _token=_TOKEN)
        if self._alias is ModelAlias.SMART:
            return CheckedAlias(ModelAlias.SMALL, _token=_TOKEN)
        return None

    @classmethod
    def without_chat_data(cls, alias: ModelAlias, machine: Machine | None = None) -> CheckedAlias:
        """A task that reads no chat at all: nothing private is in it, so the alias stands, or
        its cloud twin where no local model runs."""
        local_model = local_model_available(machine)
        return cls(alias.cloud if alias.is_local and not local_model else alias, _token=_TOKEN)

    def __repr__(self) -> str:
        return f"CheckedAlias({self._alias.value})"

    def __eq__(self, other: object) -> bool:
        return isinstance(other, CheckedAlias) and self._alias is other._alias

    def __hash__(self) -> int:
        return hash(self._alias)


class PgLocalOnly:
    """The database side of the lookup. A chat the database does not know yet is treated as
    local only: its settings may not have arrived, and the safe mistake is a slower local
    answer."""

    def __init__(self, pool: asyncpg.Pool[Any]) -> None:
        self._pool = pool

    async def any_local_only(self, chat_ids: Sequence[int]) -> bool:
        distinct = sorted(set(chat_ids))
        row = await self._pool.fetchrow(
            "SELECT count(*) AS known, count(*) FILTER (WHERE local_only) AS local "
            "FROM chats WHERE chat_id = ANY($1::bigint[])",
            distinct,
        )
        if row is None:
            return True
        return int(row["local"]) > 0 or int(row["known"]) < len(distinct)

    async def any_local_only_anywhere(self) -> bool:
        found = await self._pool.fetchval("SELECT EXISTS (SELECT 1 FROM chats WHERE local_only)")
        return bool(found)


async def check(
    requested: ModelAlias,
    scope: Scope,
    lookup: LocalOnlyLookup,
    machine: Machine | None = None,
) -> CheckedAlias:
    """The alias a task may use. A lookup that fails refuses the call rather than guessing: a
    wrong guess sends a private chat to a cloud provider.

    | Asked | A `local_only` chat in scope | Local model | Result |
    |---|---|---|---|
    | local | - | yes | the alias asked for, no lookup |
    | any | yes | yes | the local alias of that size |
    | any | yes | no | `LocalModelUnavailableError` |
    | any | no | - | the alias asked for; a local one becomes its cloud twin without a local model |
    """
    local_model = local_model_available(machine)
    if requested.is_local and local_model:
        return CheckedAlias(requested, _token=_TOKEN)
    if scope.chat_ids is not None and not scope.chat_ids:
        raise PrivacyError("an empty chat scope is ambiguous; use Scope.all_chats()")
    try:
        touches_local_only = (
            await lookup.any_local_only_anywhere()
            if scope.chat_ids is None
            else await lookup.any_local_only(scope.chat_ids)
        )
    except (OSError, asyncpg.PostgresError, TimeoutError) as error:
        raise PrivacyError(f"local_only lookup failed: {type(error).__name__}") from error
    if touches_local_only:
        if not local_model:
            raise LocalModelUnavailableError("a local_only chat and no local model on this machine")
        return CheckedAlias(requested.local, _token=_TOKEN)
    return CheckedAlias(requested if local_model else requested.cloud, _token=_TOKEN)
