from collections.abc import Sequence
from typing import Any

import pytest

from homedeck_common.privacy import (
    CheckedAlias,
    ModelAlias,
    PgLocalOnly,
    PrivacyError,
    Scope,
    check,
)


class FakeLookup:
    def __init__(self, local: bool = False, fail: bool = False) -> None:
        self.local = local
        self.fail = fail
        self.calls: list[str] = []

    async def any_local_only(self, chat_ids: Sequence[int]) -> bool:
        self.calls.append(f"chats:{sorted(chat_ids)}")
        if self.fail:
            raise OSError("database down")
        return self.local

    async def any_local_only_anywhere(self) -> bool:
        self.calls.append("anywhere")
        if self.fail:
            raise OSError("database down")
        return self.local


async def test_a_local_alias_passes_without_asking_the_database() -> None:
    lookup = FakeLookup(local=True)
    for alias in (ModelAlias.LOCAL_SMALL, ModelAlias.SMART_LOCAL):
        assert (await check(alias, Scope.chats([1]), lookup)).alias is alias
    assert lookup.calls == []


async def test_smart_stays_smart_for_public_chats() -> None:
    checked = await check(ModelAlias.SMART, Scope.chats([1, 2]), FakeLookup(local=False))
    assert checked.value == "smart"


async def test_a_local_only_chat_turns_smart_into_smart_local() -> None:
    checked = await check(ModelAlias.SMART, Scope.chats([1, 2]), FakeLookup(local=True))
    assert checked.alias is ModelAlias.SMART_LOCAL
    assert checked.value == "smart-local"


async def test_all_chats_asks_whether_any_chat_is_local_only() -> None:
    lookup = FakeLookup(local=True)
    checked = await check(ModelAlias.SMART, Scope.all_chats(), lookup)
    assert checked.alias is ModelAlias.SMART_LOCAL
    assert lookup.calls == ["anywhere"]


async def test_an_empty_chat_scope_is_refused() -> None:
    with pytest.raises(PrivacyError):
        await check(ModelAlias.SMART, Scope.chats([]), FakeLookup())


async def test_a_failing_lookup_refuses_the_call_instead_of_guessing() -> None:
    with pytest.raises(PrivacyError):
        await check(ModelAlias.SMART, Scope.chats([1]), FakeLookup(fail=True))


def test_only_check_can_build_a_checked_alias() -> None:
    with pytest.raises(TypeError):
        CheckedAlias(ModelAlias.SMART)
    with pytest.raises(TypeError):
        CheckedAlias(ModelAlias.SMART, _token=object())
    assert CheckedAlias.without_chat_data(ModelAlias.LOCAL_SMALL).value == "local-small"


def test_checked_aliases_compare_by_alias() -> None:
    a = CheckedAlias.without_chat_data(ModelAlias.SMART)
    b = CheckedAlias.without_chat_data(ModelAlias.SMART)
    assert a == b
    assert hash(a) == hash(b)
    assert a != CheckedAlias.without_chat_data(ModelAlias.SMART_LOCAL)
    assert "smart" in repr(a)


def test_only_smart_is_not_local() -> None:
    assert [alias.is_local for alias in ModelAlias] == [True, False, True]


class FakePool:
    def __init__(self, known: int, local: int, anywhere: bool = False) -> None:
        self.row = {"known": known, "local": local}
        self.anywhere = anywhere
        self.asked: list[list[int]] = []

    async def fetchrow(self, _sql: str, ids: list[int]) -> dict[str, int]:
        self.asked.append(ids)
        return self.row

    async def fetchval(self, _sql: str) -> bool:
        return self.anywhere


async def test_an_unknown_chat_counts_as_local_only() -> None:
    assert await PgLocalOnly(FakePool(known=1, local=0)).any_local_only([1, 2]) is True  # pyright: ignore[reportArgumentType]


async def test_known_public_chats_are_not_local_only() -> None:
    pool: Any = FakePool(known=2, local=0)
    lookup = PgLocalOnly(pool)
    assert await lookup.any_local_only([2, 1, 1]) is False
    assert pool.asked == [[1, 2]]


async def test_one_local_only_chat_is_enough() -> None:
    assert await PgLocalOnly(FakePool(known=2, local=1)).any_local_only([1, 2]) is True  # pyright: ignore[reportArgumentType]


async def test_the_anywhere_check_reads_the_flag() -> None:
    assert await PgLocalOnly(FakePool(0, 0, anywhere=True)).any_local_only_anywhere() is True  # pyright: ignore[reportArgumentType]
    assert await PgLocalOnly(FakePool(0, 0, anywhere=False)).any_local_only_anywhere() is False  # pyright: ignore[reportArgumentType]
