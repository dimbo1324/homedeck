import asyncio
import json
from typing import Any

import pytest

from homedeck_bot.stores import (
    ALERT_WINDOW,
    AlertCollapser,
    ConfirmationStore,
    ConversationStore,
    TokenStore,
)


class TestConfirmations:
    async def test_the_pending_action_lives_in_confirm_token_for_sixty_seconds(
        self, redis: Any
    ) -> None:
        store = ConfirmationStore(redis)
        token = await store.create(1, "chat_delete", {"key": "5"})
        assert 0 < await redis.ttl(f"confirm:{token}") <= 60
        stored = json.loads(await redis.get(f"confirm:{token}"))
        assert stored == {"action": "chat_delete", "user_id": 1, "params": {"key": "5"}}

    async def test_it_can_be_used_once_by_its_owner(self, redis: Any) -> None:
        store = ConfirmationStore(redis)
        token = await store.create(1, "trim", {"percent": 10})
        pending = await store.consume(token, 1)
        assert pending is not None
        assert (pending.action, pending.user_id, pending.params) == ("trim", 1, {"percent": 10})
        assert await store.consume(token, 1) is None
        assert await redis.exists(f"confirm:{token}") == 0

    async def test_it_is_bound_to_the_user_and_survives_a_wrong_press(self, redis: Any) -> None:
        store = ConfirmationStore(redis)
        token = await store.create(1, "logout", {})
        assert await store.consume(token, 2) is None
        assert await store.consume(token, 1) is not None

    async def test_an_expired_token_is_gone(self, redis: Any) -> None:
        store = ConfirmationStore(redis)
        token = await store.create(1, "logout", {})
        await redis.pexpire(f"confirm:{token}", 1)
        await asyncio.sleep(0.02)
        assert await store.consume(token, 1) is None

    async def test_an_unknown_token_is_none(self, redis: Any) -> None:
        assert await ConfirmationStore(redis).consume("nope", 1) is None

    async def test_a_corrupt_entry_is_none(self, redis: Any) -> None:
        await redis.set("confirm:bad", "not json")
        await redis.set("confirm:list", "[1]")
        store = ConfirmationStore(redis)
        assert await store.consume("bad", 1) is None
        assert await store.consume("list", 1) is None

    async def test_tokens_are_unique_and_fit_callback_data(self, redis: Any) -> None:
        store = ConfirmationStore(redis)
        tokens = {await store.create(1, "x", {}) for _ in range(20)}
        assert len(tokens) == 20
        assert all(len(t) <= 16 for t in tokens)

    async def test_discard(self, redis: Any) -> None:
        store = ConfirmationStore(redis)
        token = await store.create(1, "x", {})
        assert await store.discard(token, 1) is True
        assert await store.discard(token, 1) is False

    async def test_non_dict_params_become_empty(self, redis: Any) -> None:
        await redis.set("confirm:odd", json.dumps({"action": "a", "user_id": 1, "params": [1]}))
        pending = await ConfirmationStore(redis).consume("odd", 1)
        assert pending is not None
        assert pending.params == {}


class TestTokenStore:
    async def test_round_trip_with_a_ttl(self, redis: Any) -> None:
        store = TokenStore(redis, "bot:test", 100)
        token = await store.put({"a": [1, 2]})
        assert await store.get(token) == {"a": [1, 2]}
        assert 0 < await redis.ttl(f"bot:test:{token}") <= 100

    async def test_missing_and_corrupt_values_are_none(self, redis: Any) -> None:
        store = TokenStore(redis, "bot:test", 100)
        assert await store.get("absent") is None
        await redis.set("bot:test:bad", "{{")
        assert await store.get("bad") is None


class TestConversations:
    async def test_set_get_clear(self, redis: Any) -> None:
        store = ConversationStore(redis)
        assert await store.get(1) is None
        await store.set(1, "conv-1")
        assert await store.get(1) == "conv-1"
        assert await store.get(2) is None
        assert 0 < await redis.ttl("bot:conv:1") <= 1800
        await store.clear(1)
        assert await store.get(1) is None


class TestAlertCollapse:
    async def test_the_first_alert_goes_and_repeats_inside_the_window_do_not(
        self, redis: Any
    ) -> None:
        collapser = AlertCollapser(redis)
        assert await collapser.admit("disk_high:collector:") == (True, 0)
        assert await collapser.admit("disk_high:collector:") == (False, 0)
        assert await collapser.admit("disk_high:collector:") == (False, 0)
        assert 0 < await redis.ttl("bot:alert:disk_high:collector:") <= ALERT_WINDOW

    async def test_different_alerts_do_not_collapse(self, redis: Any) -> None:
        collapser = AlertCollapser(redis)
        assert (await collapser.admit("a"))[0]
        assert (await collapser.admit("b"))[0]

    async def test_after_the_window_the_next_alert_reports_how_many_were_swallowed(
        self, redis: Any
    ) -> None:
        collapser = AlertCollapser(redis)
        await collapser.admit("k")
        await collapser.admit("k")
        await collapser.admit("k")
        await redis.delete("bot:alert:k")
        assert await collapser.admit("k") == (True, 2)
        await redis.delete("bot:alert:k")
        assert await collapser.admit("k") == (True, 0)

    async def test_release_lets_a_retry_through(self, redis: Any) -> None:
        collapser = AlertCollapser(redis)
        await collapser.admit("k")
        await collapser.release("k")
        assert (await collapser.admit("k"))[0] is True


@pytest.mark.parametrize("seconds", [300])
def test_the_window_is_five_minutes(seconds: int) -> None:
    assert seconds == ALERT_WINDOW
