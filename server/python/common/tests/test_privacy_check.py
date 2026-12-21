from collections.abc import Sequence
from typing import Any

import pytest
from common_helpers import CLOUD_ONLY, WITH_LOCAL

from homedeck_common.privacy import (
    CheckedAlias,
    LocalModelUnavailableError,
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


ALL = list(ModelAlias)
LOCAL_OF = {
    ModelAlias.SMART: ModelAlias.SMART_LOCAL,
    ModelAlias.SMART_LOCAL: ModelAlias.SMART_LOCAL,
    ModelAlias.SMALL: ModelAlias.LOCAL_SMALL,
    ModelAlias.LOCAL_SMALL: ModelAlias.LOCAL_SMALL,
}
CLOUD_OF = {
    ModelAlias.SMART: ModelAlias.SMART,
    ModelAlias.SMART_LOCAL: ModelAlias.SMART,
    ModelAlias.SMALL: ModelAlias.SMALL,
    ModelAlias.LOCAL_SMALL: ModelAlias.SMALL,
}
SCOPES = [Scope.chats([1, 2]), Scope.all_chats()]


@pytest.mark.parametrize("alias", [ModelAlias.LOCAL_SMALL, ModelAlias.SMART_LOCAL])
async def test_with_a_local_model_a_local_alias_passes_without_asking_the_database(
    alias: ModelAlias,
) -> None:
    lookup = FakeLookup(fail=True)
    assert (await check(alias, Scope.chats([1]), lookup, WITH_LOCAL)).alias is alias
    assert lookup.calls == []


@pytest.mark.parametrize("machine", [WITH_LOCAL, CLOUD_ONLY])
@pytest.mark.parametrize("scope", SCOPES)
@pytest.mark.parametrize("alias", [ModelAlias.SMART, ModelAlias.SMALL])
async def test_a_cloud_alias_stands_when_no_chat_is_local_only(
    alias: ModelAlias, scope: Scope, machine: Any
) -> None:
    assert (await check(alias, scope, FakeLookup(local=False), machine)).alias is alias


@pytest.mark.parametrize("scope", SCOPES)
@pytest.mark.parametrize("alias", ALL)
async def test_with_a_local_model_a_local_only_chat_turns_every_alias_local_of_its_size(
    alias: ModelAlias, scope: Scope
) -> None:
    checked = await check(alias, scope, FakeLookup(local=True), WITH_LOCAL)
    assert checked.alias is LOCAL_OF[alias]
    assert checked.alias.is_local


@pytest.mark.parametrize("scope", SCOPES)
@pytest.mark.parametrize("alias", ALL)
async def test_without_a_local_model_a_local_only_chat_reaches_no_model_at_all(
    alias: ModelAlias, scope: Scope
) -> None:
    with pytest.raises(LocalModelUnavailableError):
        await check(alias, scope, FakeLookup(local=True), CLOUD_ONLY)


@pytest.mark.parametrize("scope", SCOPES)
@pytest.mark.parametrize("alias", ALL)
async def test_without_a_local_model_a_local_alias_becomes_its_cloud_twin(
    alias: ModelAlias, scope: Scope
) -> None:
    checked = await check(alias, scope, FakeLookup(local=False), CLOUD_ONLY)
    assert checked.alias is CLOUD_OF[alias]
    assert not checked.alias.is_local


def test_the_unavailable_model_is_a_privacy_error_that_a_caller_can_tell_apart() -> None:
    assert issubclass(LocalModelUnavailableError, PrivacyError)


async def test_an_empty_chat_scope_is_refused() -> None:
    for machine in (WITH_LOCAL, CLOUD_ONLY):
        with pytest.raises(PrivacyError, match="empty"):
            await check(ModelAlias.SMART, Scope.chats([]), FakeLookup(), machine)


@pytest.mark.parametrize("alias", ALL)
async def test_a_failing_lookup_refuses_the_call_instead_of_guessing(alias: ModelAlias) -> None:
    for machine in (WITH_LOCAL, CLOUD_ONLY):
        if alias.is_local and machine.local_model:
            continue
        with pytest.raises(PrivacyError, match="lookup failed"):
            await check(alias, Scope.chats([1]), FakeLookup(fail=True), machine)


def test_only_check_can_build_a_checked_alias() -> None:
    with pytest.raises(TypeError):
        CheckedAlias(ModelAlias.SMART)
    with pytest.raises(TypeError):
        CheckedAlias(ModelAlias.SMART, _token=object())


def test_a_task_without_chat_data_keeps_its_alias_or_takes_the_cloud_twin() -> None:
    local = CheckedAlias.without_chat_data(ModelAlias.LOCAL_SMALL, WITH_LOCAL)
    assert local.value == "local-small"
    twin = CheckedAlias.without_chat_data(ModelAlias.LOCAL_SMALL, CLOUD_ONLY)
    assert twin.value == "small"
    assert CheckedAlias.without_chat_data(ModelAlias.SMART, CLOUD_ONLY).value == "smart"


def test_checked_aliases_compare_by_alias() -> None:
    a = CheckedAlias.without_chat_data(ModelAlias.SMART)
    b = CheckedAlias.without_chat_data(ModelAlias.SMART)
    assert a == b
    assert hash(a) == hash(b)
    assert a != CheckedAlias.without_chat_data(ModelAlias.SMALL)
    assert "smart" in repr(a)


def test_which_aliases_are_local() -> None:
    assert {alias: alias.is_local for alias in ModelAlias} == {
        ModelAlias.LOCAL_SMALL: True,
        ModelAlias.SMART: False,
        ModelAlias.SMART_LOCAL: True,
        ModelAlias.SMALL: False,
    }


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
