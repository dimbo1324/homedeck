from collections.abc import Sequence
from typing import Any

import asyncpg
import pytest
from common_helpers import WITH_LOCAL

from homedeck_common.privacy import (
    CheckedAlias,
    ModelAlias,
    PgLocalOnly,
    PrivacyError,
    Scope,
    check,
)


class FakeLookup:
    def __init__(self, local: bool = False, error: Exception | None = None) -> None:
        self.local = local
        self.error = error
        self.calls: list[Any] = []

    async def any_local_only(self, chat_ids: Sequence[int]) -> bool:
        self.calls.append(("chats", tuple(chat_ids)))
        if self.error:
            raise self.error
        return self.local

    async def any_local_only_anywhere(self) -> bool:
        self.calls.append(("anywhere",))
        if self.error:
            raise self.error
        return self.local


class TestCheck:
    @pytest.mark.parametrize("alias", [ModelAlias.LOCAL_SMALL, ModelAlias.SMART_LOCAL])
    async def test_a_local_alias_passes_without_asking_the_database(
        self, alias: ModelAlias
    ) -> None:
        lookup = FakeLookup(local=True)
        checked = await check(alias, Scope.chats([1]), lookup, WITH_LOCAL)
        assert checked.alias is alias
        assert lookup.calls == []

    async def test_the_cloud_alias_stands_when_no_chat_is_local_only(self) -> None:
        lookup = FakeLookup(local=False)
        checked = await check(ModelAlias.SMART, Scope.chats([1, 2]), lookup)
        assert checked.alias is ModelAlias.SMART
        assert lookup.calls == [("chats", (1, 2))]

    async def test_any_local_only_chat_turns_the_cloud_alias_into_smart_local(self) -> None:
        checked = await check(
            ModelAlias.SMART, Scope.chats([1, 2]), FakeLookup(local=True), WITH_LOCAL
        )
        assert checked.alias is ModelAlias.SMART_LOCAL
        assert checked.value == "smart-local"

    async def test_the_whole_archive_scope_asks_about_every_chat(self) -> None:
        lookup = FakeLookup(local=True)
        checked = await check(ModelAlias.SMART, Scope.all_chats(), lookup, WITH_LOCAL)
        assert checked.alias is ModelAlias.SMART_LOCAL
        assert lookup.calls == [("anywhere",)]

    async def test_an_empty_scope_is_ambiguous_and_refused(self) -> None:
        lookup = FakeLookup()
        with pytest.raises(PrivacyError, match="empty"):
            await check(ModelAlias.SMART, Scope.chats([]), lookup)
        assert lookup.calls == []

    @pytest.mark.parametrize("error", [OSError("x"), TimeoutError(), asyncpg.PostgresError("boom")])
    async def test_a_failed_lookup_refuses_instead_of_guessing(self, error: Exception) -> None:
        with pytest.raises(PrivacyError, match="lookup failed"):
            await check(ModelAlias.SMART, Scope.chats([1]), FakeLookup(error=error))

    async def test_the_refusal_names_only_the_error_type(self) -> None:
        with pytest.raises(PrivacyError) as raised:
            await check(
                ModelAlias.SMART, Scope.all_chats(), FakeLookup(error=OSError("password=hunter2"))
            )
        assert "hunter2" not in str(raised.value)


class TestCheckedAlias:
    def test_it_cannot_be_constructed_directly(self) -> None:
        with pytest.raises(TypeError):
            CheckedAlias(ModelAlias.SMART)
        with pytest.raises(TypeError):
            CheckedAlias(ModelAlias.SMART, _token=object())

    def test_a_prompt_without_chat_data_may_use_any_alias(self) -> None:
        checked = CheckedAlias.without_chat_data(ModelAlias.SMART)
        assert checked.alias is ModelAlias.SMART
        assert checked == CheckedAlias.without_chat_data(ModelAlias.SMART)
        assert checked != CheckedAlias.without_chat_data(ModelAlias.LOCAL_SMALL, WITH_LOCAL)
        assert hash(checked) == hash(CheckedAlias.without_chat_data(ModelAlias.SMART))
        assert repr(checked) == "CheckedAlias(smart)"

    def test_is_local(self) -> None:
        assert ModelAlias.LOCAL_SMALL.is_local
        assert ModelAlias.SMART_LOCAL.is_local
        assert not ModelAlias.SMART.is_local


class FakePool:
    def __init__(self, row: Any = None, value: Any = None) -> None:
        self.row = row
        self.value = value
        self.queries: list[tuple[str, tuple[Any, ...]]] = []

    async def fetchrow(self, query: str, *args: Any) -> Any:
        self.queries.append((query, args))
        return self.row

    async def fetchval(self, query: str, *args: Any) -> Any:
        self.queries.append((query, args))
        return self.value


class TestPgLocalOnly:
    async def test_all_known_and_none_local(self) -> None:
        pool = FakePool(row={"known": 2, "local": 0})
        assert await PgLocalOnly(pool).any_local_only([2, 1, 2]) is False  # pyright: ignore[reportArgumentType]
        assert pool.queries[0][1] == ([1, 2],)

    async def test_a_local_only_chat(self) -> None:
        assert await PgLocalOnly(FakePool(row={"known": 1, "local": 1})).any_local_only([1]) is True  # pyright: ignore[reportArgumentType]

    async def test_a_chat_the_database_does_not_know_counts_as_local_only(self) -> None:
        pool = FakePool(row={"known": 1, "local": 0})
        assert await PgLocalOnly(pool).any_local_only([1, 2]) is True  # pyright: ignore[reportArgumentType]

    async def test_no_row_counts_as_local_only(self) -> None:
        assert await PgLocalOnly(FakePool(row=None)).any_local_only([1]) is True  # pyright: ignore[reportArgumentType]

    @pytest.mark.parametrize(("value", "expected"), [(True, True), (False, False), (None, False)])
    async def test_anywhere(self, value: Any, expected: bool) -> None:
        assert await PgLocalOnly(FakePool(value=value)).any_local_only_anywhere() is expected  # pyright: ignore[reportArgumentType]


class TestDegradedFor:
    def test_a_cloud_alias_steps_down_to_the_local_twin_of_the_same_size(self) -> None:
        smart = CheckedAlias.without_chat_data(ModelAlias.SMART, WITH_LOCAL)
        small = CheckedAlias.without_chat_data(ModelAlias.SMALL, WITH_LOCAL)
        twin = smart.degraded_for(True)
        assert twin is not None
        assert twin.alias is ModelAlias.SMART_LOCAL
        twin = small.degraded_for(True)
        assert twin is not None
        assert twin.alias is ModelAlias.LOCAL_SMALL

    def test_without_a_local_model_smart_steps_down_to_small_and_small_to_nothing(self) -> None:
        smart = CheckedAlias.without_chat_data(ModelAlias.SMART, WITH_LOCAL)
        below = smart.degraded_for(False)
        assert below is not None
        assert below.alias is ModelAlias.SMALL
        assert below.degraded_for(False) is None

    def test_a_local_alias_has_nothing_to_step_down_to(self) -> None:
        local = CheckedAlias.without_chat_data(ModelAlias.SMART_LOCAL, WITH_LOCAL)
        assert local.degraded_for(True) is None
