"""The spending guard (`spending.rs`, Q73 item 9): the day's tokens counted per alias and per the
model that really answered, a refusal of a paid call once the day's limit is reached, and the
facts about the free chain that the control API's watch warns the owner from.

The count lives in the `model_spending` and `model_chain_days` tables (migration 0007), shared
with the Rust services: `PgSpending` runs the same statements as `server-db`'s ledger.
`LlmClient` holds a `Spending`; it asks `admit()` before a call and tells `record_reply()` or
`record_failure()` after it. A local alias is never limited; a cloud alias only when
`[spending]` calls it paid and gives it a limit above zero. When the day's count cannot be
read, a limited call is refused: a refusal only steps the caller down to the local twin or
skips the step, while a wrong "fine" costs money.
"""

from __future__ import annotations

import json
from collections.abc import Callable
from dataclasses import dataclass
from datetime import UTC, datetime, tzinfo
from enum import StrEnum
from typing import Any, Final, Protocol

import asyncpg

from homedeck_common.errors import CommonError
from homedeck_common.logging import get_logger
from homedeck_common.privacy import ModelAlias
from homedeck_common.settings import SpendingConfig

log = get_logger(__name__)

CHARS_PER_TOKEN: Final = 3
_LEDGER_ERRORS: Final = (OSError, asyncpg.PostgresError, TimeoutError)


class ChainOutcome(StrEnum):
    CLEAN = "clean"
    DEGRADED = "degraded"
    EXHAUSTED = "exhausted"
    REFUSED = "refused"


@dataclass(frozen=True, slots=True)
class UsageRecord:
    day: str
    alias: str
    model: str
    tokens_in: int
    tokens_out: int
    estimated: bool


@dataclass(frozen=True, slots=True)
class ChainRecord:
    day: str
    alias: str
    outcome: ChainOutcome


@dataclass(frozen=True, slots=True)
class ReplyFacts:
    model: str
    tokens_in: int
    tokens_out: int
    estimated: bool
    fallbacks: int


class RefusalError(CommonError):
    """A paid call was not made: `reason` is `limit_reached` or `count_unreadable`."""

    def __init__(self, alias: str, reason: str, used: int = 0, limit: int = 0) -> None:
        self.alias = alias
        self.reason = reason
        self.used = used
        self.limit = limit
        if reason == "limit_reached":
            message = f"the daily token limit of alias `{alias}` is reached: {used} of {limit}"
        else:
            message = (
                f"the day's token count of alias `{alias}` could not be read, "
                "so its paid call is refused"
            )
        super().__init__(message)


class SpendingLedger(Protocol):
    async def used_tokens(self, day: str, alias: str) -> int: ...

    async def add_usage(self, record: UsageRecord) -> None: ...

    async def note_chain(self, record: ChainRecord) -> None: ...


_ADD_USAGE: Final = (
    "INSERT INTO model_spending "
    "(day, alias, model, calls, tokens_in, tokens_out, estimated_calls, estimated_tokens) "
    "VALUES ($1::text::date, $2, $3, 1, $4, $5, $6, $7) "
    "ON CONFLICT (day, alias, model) DO UPDATE SET "
    "calls = model_spending.calls + 1, "
    "tokens_in = model_spending.tokens_in + EXCLUDED.tokens_in, "
    "tokens_out = model_spending.tokens_out + EXCLUDED.tokens_out, "
    "estimated_calls = model_spending.estimated_calls + EXCLUDED.estimated_calls, "
    "estimated_tokens = model_spending.estimated_tokens + EXCLUDED.estimated_tokens, "
    "updated_at = now()"
)

_NOTE_CHAIN: Final = (
    "INSERT INTO model_chain_days "
    "(day, alias, refused, degraded, exhausted, clean, "
    "last_refused_at, last_degraded_at, last_exhausted_at, last_clean_at) "
    "VALUES ($1::text::date, $2, $3::bigint, $4::bigint, $5::bigint, $6::bigint, "
    "CASE WHEN $3::bigint > 0 THEN now() END, CASE WHEN $4::bigint > 0 THEN now() END, "
    "CASE WHEN $5::bigint > 0 THEN now() END, CASE WHEN $6::bigint > 0 THEN now() END) "
    "ON CONFLICT (day, alias) DO UPDATE SET "
    "refused = model_chain_days.refused + EXCLUDED.refused, "
    "degraded = model_chain_days.degraded + EXCLUDED.degraded, "
    "exhausted = model_chain_days.exhausted + EXCLUDED.exhausted, "
    "clean = model_chain_days.clean + EXCLUDED.clean, "
    "last_refused_at = COALESCE(EXCLUDED.last_refused_at, model_chain_days.last_refused_at), "
    "last_degraded_at = COALESCE(EXCLUDED.last_degraded_at, model_chain_days.last_degraded_at), "
    "last_exhausted_at = "
    "COALESCE(EXCLUDED.last_exhausted_at, model_chain_days.last_exhausted_at), "
    "last_clean_at = COALESCE(EXCLUDED.last_clean_at, model_chain_days.last_clean_at)"
)


class PgSpending:
    """The ledger in Postgres: every add is one atomic upsert."""

    def __init__(self, pool: asyncpg.Pool[Any]) -> None:
        self._pool = pool

    async def used_tokens(self, day: str, alias: str) -> int:
        used = await self._pool.fetchval(
            "SELECT COALESCE(sum(tokens_in + tokens_out), 0)::bigint FROM model_spending "
            "WHERE day = $1::text::date AND alias = $2",
            day,
            alias,
        )
        return int(used or 0)

    async def add_usage(self, record: UsageRecord) -> None:
        tokens = record.tokens_in + record.tokens_out
        await self._pool.execute(
            _ADD_USAGE,
            record.day,
            record.alias,
            record.model,
            record.tokens_in,
            record.tokens_out,
            int(record.estimated),
            tokens if record.estimated else 0,
        )

    async def note_chain(self, record: ChainRecord) -> None:
        def one(wanted: ChainOutcome) -> int:
            return int(record.outcome is wanted)

        await self._pool.execute(
            _NOTE_CHAIN,
            record.day,
            record.alias,
            one(ChainOutcome.REFUSED),
            one(ChainOutcome.DEGRADED),
            one(ChainOutcome.EXHAUSTED),
            one(ChainOutcome.CLEAN),
        )


def day_of(at: datetime, zone: tzinfo) -> str:
    """The counting day of an instant, `YYYY-MM-DD` in `zone`."""
    return at.astimezone(zone).date().isoformat()


def _tokens_of(chars: int) -> int:
    return -(-chars // CHARS_PER_TOKEN)


def _message_chars(message: Any) -> int:
    text = len(message.content) if message.content else 0
    calls = 0
    tool_calls: list[dict[str, Any]] = message.tool_calls or []
    for call in tool_calls:
        function: dict[str, Any] = call.get("function") or {}
        calls += len(str(function.get("name", ""))) + len(str(function.get("arguments", "")))
    return text + calls


def estimate_prompt_tokens(messages: list[Any], tools: list[dict[str, Any]]) -> int:
    """For a reply with no usage block; on the high side on purpose (three characters a token)."""
    chars = sum(_message_chars(message) for message in messages)
    chars += sum(len(json.dumps(tool, ensure_ascii=False, separators=(",", ":"))) for tool in tools)
    return _tokens_of(chars)


def estimate_completion_tokens(message: Any) -> int:
    return _tokens_of(_message_chars(message))


class Spending:
    def __init__(
        self,
        config: SpendingConfig,
        zone: tzinfo,
        ledger: SpendingLedger,
        clock: Callable[[], datetime] | None = None,
    ) -> None:
        self.config = config
        self._zone = zone
        self._ledger = ledger
        self._clock = clock or (lambda: datetime.now(UTC))

    def day(self, at: datetime | None = None) -> str:
        return day_of(at or self._clock(), self._zone)

    async def admit(self, alias: ModelAlias, at: datetime | None = None) -> None:
        """Returns when a call to `alias` may be made now; raises `RefusalError` otherwise."""
        if alias.is_local:
            return
        limit = self.config.limit_for(alias.value)
        if limit is None:
            return
        day = self.day(at)
        try:
            used = await self._ledger.used_tokens(day, alias.value)
        except _LEDGER_ERRORS as error:
            log.warning(
                "the day's token count could not be read",
                alias=alias.value,
                error_type=type(error).__name__,
            )
            refusal = RefusalError(alias.value, "count_unreadable")
        else:
            if used < limit:
                return
            refusal = RefusalError(alias.value, "limit_reached", used, limit)
        log.warning("a paid model call was refused", alias=alias.value, reason=refusal.reason)
        await self._note(day, alias, ChainOutcome.REFUSED)
        raise refusal

    async def record_reply(self, alias: ModelAlias, facts: ReplyFacts) -> None:
        """Adds a reply to the day's count; a reply is never lost to a failing ledger."""
        day = self.day()
        record = UsageRecord(
            day, alias.value, facts.model, facts.tokens_in, facts.tokens_out, facts.estimated
        )
        try:
            await self._ledger.add_usage(record)
        except _LEDGER_ERRORS as error:
            log.warning(
                "a reply's tokens could not be counted",
                alias=alias.value,
                error_type=type(error).__name__,
            )
        if not alias.is_local:
            degraded = facts.fallbacks >= self.config.exhausted_after_fallbacks
            await self._note(day, alias, ChainOutcome.DEGRADED if degraded else ChainOutcome.CLEAN)

    async def record_failure(self, alias: ModelAlias, status: int | None) -> None:
        """A call that came back as an HTTP failure of the gateway (`status`), or did not reach
        it (None). Only a 429 or a 5xx says the chain ran out of models."""
        ran_out = status is not None and (status == 429 or 500 <= status < 600)
        if alias.is_local or not ran_out:
            return
        await self._note(self.day(), alias, ChainOutcome.EXHAUSTED)

    async def _note(self, day: str, alias: ModelAlias, outcome: ChainOutcome) -> None:
        try:
            await self._ledger.note_chain(ChainRecord(day, alias.value, outcome))
        except _LEDGER_ERRORS as error:
            log.warning(
                "the model chain's state could not be noted",
                alias=alias.value,
                error_type=type(error).__name__,
            )
