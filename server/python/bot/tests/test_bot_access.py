from typing import Any

from aiogram.types import Chat, Message, Update, User
from bot_helpers import NOW, FakeBot, make_callback, make_message, make_update

from homedeck_bot.access import AUDIT_THROTTLE_S, OwnerOnlyMiddleware, update_user
from homedeck_common.api import AuditRecord
from homedeck_common.errors import ApiError

OWNER, STRANGER = 1, 99


def make_middleware(control: Any, redis: Any) -> OwnerOnlyMiddleware:
    return OwnerOnlyMiddleware(frozenset({OWNER}), control, redis)


class Probe:
    def __init__(self) -> None:
        self.calls = 0

    async def __call__(self, event: Any, data: dict[str, Any]) -> str:
        self.calls += 1
        return "handled"


async def test_an_owner_reaches_the_handler(bot: FakeBot, control: Any, redis: Any) -> None:
    probe = Probe()
    update = make_update(message=make_message(bot, "/status", OWNER))
    assert await make_middleware(control, redis)(probe, update, {}) == "handled"
    assert probe.calls == 1
    control.audit.assert_not_called()


async def test_an_owners_button_press_reaches_the_handler(
    bot: FakeBot, control: Any, redis: Any
) -> None:
    probe = Probe()
    update = make_update(callback=make_callback(bot, "noop", OWNER))
    assert await make_middleware(control, redis)(probe, update, {}) == "handled"


async def test_a_stranger_gets_silence_and_one_audit_record(
    bot: FakeBot, control: Any, redis: Any
) -> None:
    probe = Probe()
    middleware = make_middleware(control, redis)
    update = make_update(message=make_message(bot, "/status", STRANGER))
    assert await middleware(probe, update, {}) is None
    assert probe.calls == 0
    assert bot.calls == []
    control.for_actor.assert_called_with(f"tg:{STRANGER}")
    record: AuditRecord = control.audit.call_args.args[0]
    assert (record.action, record.params, record.result) == (
        "stranger",
        {"user_id": STRANGER},
        "ignored",
    )


async def test_the_record_holds_only_the_user_id_never_the_text(
    bot: FakeBot, control: Any, redis: Any
) -> None:
    update = make_update(message=make_message(bot, "SECRET MESSAGE TEXT", STRANGER))
    await make_middleware(control, redis)(Probe(), update, {})
    record: AuditRecord = control.audit.call_args.args[0]
    assert "SECRET" not in record.model_dump_json()


async def test_repeats_inside_the_throttle_window_are_not_audited_again(
    bot: FakeBot, control: Any, redis: Any
) -> None:
    middleware = make_middleware(control, redis)
    for _ in range(3):
        await middleware(Probe(), make_update(message=make_message(bot, "hi", STRANGER)), {})
    assert control.audit.await_count == 1
    assert 0 < await redis.ttl(f"bot:stranger:{STRANGER}") <= AUDIT_THROTTLE_S


async def test_each_stranger_is_audited_once(bot: FakeBot, control: Any, redis: Any) -> None:
    middleware = make_middleware(control, redis)
    for user in (98, 99, 98):
        await middleware(Probe(), make_update(message=make_message(bot, "hi", user)), {})
    assert control.audit.await_count == 2


async def test_a_strangers_button_press_is_ignored_too(
    bot: FakeBot, control: Any, redis: Any
) -> None:
    probe = Probe()
    update = make_update(callback=make_callback(bot, "cf:token:1", STRANGER))
    assert await make_middleware(control, redis)(probe, update, {}) is None
    assert probe.calls == 0
    assert bot.calls == []
    control.audit.assert_awaited_once()


async def test_an_audit_failure_does_not_break_the_silence(
    bot: FakeBot, control: Any, redis: Any
) -> None:
    control.audit.side_effect = ApiError(503, "collector_unavailable", "x")
    probe = Probe()
    update = make_update(message=make_message(bot, "hi", STRANGER))
    assert await make_middleware(control, redis)(probe, update, {}) is None
    assert probe.calls == 0


async def test_bots_and_updates_without_a_user_are_dropped_without_audit(
    control: Any, redis: Any, bot: FakeBot
) -> None:
    middleware = make_middleware(control, redis)
    robot = Message(
        message_id=1,
        date=NOW,
        chat=Chat(id=5, type="private"),
        from_user=User(id=5, is_bot=True, first_name="b"),
        text="x",
    ).as_(bot)
    probe = Probe()
    assert await middleware(probe, make_update(message=robot), {}) is None
    assert await middleware(probe, Update(update_id=2), {}) is None
    assert await middleware(probe, object(), {}) is None  # pyright: ignore[reportArgumentType]
    assert probe.calls == 0
    control.audit.assert_not_called()


def test_update_user(bot: FakeBot) -> None:
    assert update_user(make_update(message=make_message(bot, "x", 7))).id == 7  # pyright: ignore[reportOptionalMemberAccess]
    assert update_user(make_update(callback=make_callback(bot, "d", 8))).id == 8  # pyright: ignore[reportOptionalMemberAccess]
    assert update_user(Update(update_id=1)) is None
