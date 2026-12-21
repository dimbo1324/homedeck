import asyncio
from datetime import UTC, datetime
from zoneinfo import ZoneInfo

import pytest
from common_helpers import MemoryLedger

from homedeck_common.llm import ChatMessage
from homedeck_common.privacy import ModelAlias
from homedeck_common.settings import SpendingConfig
from homedeck_common.spending import (
    ChainOutcome,
    RefusalError,
    ReplyFacts,
    Spending,
    UsageRecord,
    day_of,
    estimate_completion_tokens,
    estimate_prompt_tokens,
)

UTC_ZONE = ZoneInfo("UTC")
MONTEVIDEO = ZoneInfo("America/Montevideo")


def guard(
    paid: list[str] | None = None,
    limit: int = 0,
    zone: ZoneInfo = UTC_ZONE,
    fallbacks: int = 2,
) -> tuple[Spending, MemoryLedger]:
    ledger = MemoryLedger()
    config = SpendingConfig(
        paid_aliases=paid if paid is not None else ["smart"],
        daily_tokens=limit,
        exhausted_after_fallbacks=fallbacks,
    )
    return Spending(config, zone, ledger), ledger


def reply(tokens_in: int, tokens_out: int, fallbacks: int = 0) -> ReplyFacts:
    return ReplyFacts("gemini-test", tokens_in, tokens_out, False, fallbacks)


async def test_a_paid_alias_is_admitted_below_its_limit_and_refused_at_it() -> None:
    spending, _ = guard(limit=100)
    await spending.admit(ModelAlias.SMART)
    await spending.record_reply(ModelAlias.SMART, reply(60, 39))
    await spending.admit(ModelAlias.SMART)
    await spending.record_reply(ModelAlias.SMART, reply(1, 0))
    with pytest.raises(RefusalError) as refused:
        await spending.admit(ModelAlias.SMART)
    assert (refused.value.reason, refused.value.used, refused.value.limit) == (
        "limit_reached",
        100,
        100,
    )
    assert "daily token limit" in str(refused.value)


async def test_a_local_alias_is_never_limited_even_when_the_count_is_unreadable() -> None:
    spending, ledger = guard(limit=1)
    for alias in (ModelAlias.LOCAL_SMALL, ModelAlias.SMART_LOCAL):
        await spending.record_reply(alias, reply(10_000, 10_000))
        await spending.admit(alias)
    ledger.broken = True
    await spending.admit(ModelAlias.SMART_LOCAL)


async def test_an_alias_that_is_not_paid_or_has_no_limit_is_only_counted() -> None:
    spending, ledger = guard(limit=0)
    await spending.record_reply(ModelAlias.SMART, reply(9_000, 9_000))
    await spending.record_reply(ModelAlias.SMALL, reply(9_000, 9_000))
    await spending.admit(ModelAlias.SMART)
    await spending.admit(ModelAlias.SMALL)
    assert await ledger.used_tokens(spending.day(), "smart") == 18_000


async def test_a_new_day_in_the_zone_starts_the_count_over() -> None:
    spending, ledger = guard(limit=100, zone=MONTEVIDEO)
    await ledger.add_usage(UsageRecord("2026-12-20", "smart", "", 100, 0, False))
    before = datetime(2026, 12, 21, 2, 59, 59, tzinfo=UTC)
    after = datetime(2026, 12, 21, 3, 0, 0, tzinfo=UTC)
    assert (spending.day(before), spending.day(after)) == ("2026-12-20", "2026-12-21")
    with pytest.raises(RefusalError):
        await spending.admit(ModelAlias.SMART, before)
    await spending.admit(ModelAlias.SMART, after)


def test_the_utc_day_ignores_the_owner_clock() -> None:
    assert day_of(datetime(2026, 12, 21, 2, 59, 59, tzinfo=UTC), UTC_ZONE) == "2026-12-21"
    assert day_of(datetime(2026, 12, 20, 23, 59, 59, tzinfo=UTC), UTC_ZONE) == "2026-12-20"


async def test_a_count_that_cannot_be_read_refuses_a_limited_call_and_only_that() -> None:
    spending, ledger = guard(limit=100)
    ledger.broken = True
    with pytest.raises(RefusalError) as refused:
        await spending.admit(ModelAlias.SMART)
    assert refused.value.reason == "count_unreadable"
    await spending.admit(ModelAlias.SMALL)
    await spending.admit(ModelAlias.LOCAL_SMALL)
    assert ledger.outcomes() == [ChainOutcome.REFUSED]


async def test_the_limit_reached_between_check_and_call_is_kept_and_the_next_call_refused() -> None:
    spending, _ = guard(limit=100)
    await spending.record_reply(ModelAlias.SMART, reply(90, 0))
    await spending.admit(ModelAlias.SMART)
    await spending.admit(ModelAlias.SMART)
    await spending.record_reply(ModelAlias.SMART, reply(40, 10))
    await spending.record_reply(ModelAlias.SMART, reply(40, 10))
    with pytest.raises(RefusalError) as refused:
        await spending.admit(ModelAlias.SMART)
    assert refused.value.used == 190


async def test_concurrent_replies_are_all_counted() -> None:
    spending, ledger = guard(limit=0)
    await asyncio.gather(*(spending.record_reply(ModelAlias.SMART, reply(3, 2)) for _ in range(50)))
    assert await ledger.used_tokens(spending.day(), "smart") == 250


async def test_an_estimated_reply_is_marked_as_one() -> None:
    spending, ledger = guard(limit=0)
    await spending.record_reply(ModelAlias.SMART, ReplyFacts("m", 7, 3, True, 0))
    assert ledger.usage[0].estimated
    assert ledger.usage[0].model == "m"


async def test_a_reply_after_enough_fallbacks_is_degraded_and_a_first_choice_is_clean() -> None:
    spending, ledger = guard(paid=[], fallbacks=2)
    for fallbacks in (0, 1, 2, 3):
        await spending.record_reply(ModelAlias.SMALL, reply(1, 1, fallbacks))
    assert ledger.outcomes() == [
        ChainOutcome.CLEAN,
        ChainOutcome.CLEAN,
        ChainOutcome.DEGRADED,
        ChainOutcome.DEGRADED,
    ]


async def test_only_a_429_or_a_5xx_says_the_chain_ran_out() -> None:
    spending, ledger = guard(paid=[])
    for status in (400, 401, 404, None):
        await spending.record_failure(ModelAlias.SMART, status)
    assert ledger.outcomes() == []
    for status in (429, 500, 502, 503):
        await spending.record_failure(ModelAlias.SMART, status)
    assert ledger.outcomes() == [ChainOutcome.EXHAUSTED] * 4


async def test_a_local_model_has_no_chain_to_run_out() -> None:
    spending, ledger = guard(paid=[])
    await spending.record_failure(ModelAlias.SMART_LOCAL, 503)
    await spending.record_reply(ModelAlias.SMART_LOCAL, reply(1, 1))
    assert ledger.outcomes() == []


async def test_a_ledger_that_fails_on_write_never_loses_the_reply() -> None:
    spending, ledger = guard(limit=0)
    ledger.fail_writes = True
    await spending.record_reply(ModelAlias.SMART, reply(1, 1))
    assert ledger.usage == []


def test_an_estimate_rounds_up_and_counts_tool_definitions_and_calls() -> None:
    tools = [{"type": "function"}]
    tool_chars = len('{"type":"function"}')
    assert estimate_prompt_tokens([ChatMessage.user("abcd")], tools) == -(-(4 + tool_chars) // 3)
    assert estimate_completion_tokens(ChatMessage.assistant("")) == 0
    assert estimate_completion_tokens(ChatMessage.assistant("a")) == 1
    assert estimate_completion_tokens(ChatMessage.assistant("абвгде")) == 2
    call = {"function": {"name": "ab", "arguments": "cdef"}}
    assert estimate_completion_tokens(ChatMessage("assistant", None, [call])) == 2
