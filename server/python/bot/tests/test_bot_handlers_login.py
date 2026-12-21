import json
from typing import Any

import pytest
import structlog
from aiogram.exceptions import TelegramBadRequest
from aiogram.methods import DeleteMessage
from bot_helpers import FakeBot, make_message
from structlog.testing import capture_logs

from homedeck_bot import texts
from homedeck_bot.handlers import confirm, login
from homedeck_bot.states import LoginFlow
from homedeck_common.api import LoginState

PHONE = "+59899123456"
CODE = "7 3 9 4 1"


def scan(value: object, needles: list[str]) -> bool:
    text = json.dumps(value, default=str, ensure_ascii=False)
    return any(needle in text for needle in needles)


async def all_redis_text(redis: Any) -> str:
    keys = [key async for key in redis.scan_iter("*")]
    return " ".join([str(await redis.get(key)) for key in keys])


@pytest.fixture
def logged(monkeypatch: pytest.MonkeyPatch) -> Any:
    monkeypatch.setattr(login, "log", structlog.get_logger("test"))
    with capture_logs() as entries:
        yield entries


class TestPhone:
    async def test_login_asks_for_the_phone(self, bot: FakeBot, state: Any) -> None:
        await login.login_command(make_message(bot, "/login"), state)
        assert await state.get_state() == LoginFlow.phone.state
        assert bot.texts == [texts.LOGIN_PHONE_PROMPT]

    async def test_the_phone_goes_to_the_api_and_the_message_is_deleted(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(LoginFlow.phone)
        control.login_start.return_value = LoginState(step="code_sent")
        await login.on_phone(make_message(bot, "+598 99-123-456"), ctx, state)
        control.login_start.assert_awaited_once_with(PHONE)
        assert len(bot.of(DeleteMessage)) == 1
        assert await state.get_state() == LoginFlow.code.state
        assert bot.texts == [texts.LOGIN_CODE_PROMPT]

    async def test_a_bad_phone_is_not_sent_anywhere_but_is_still_deleted(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(LoginFlow.phone)
        await login.on_phone(make_message(bot, "hello"), ctx, state)
        control.login_start.assert_not_called()
        assert len(bot.of(DeleteMessage)) == 1
        assert bot.texts == [texts.LOGIN_BAD_PHONE]
        assert await state.get_state() == LoginFlow.phone.state

    async def test_the_phone_is_not_echoed_stored_or_logged(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, redis: Any, logged: Any
    ) -> None:
        await state.set_state(LoginFlow.phone)
        control.login_start.return_value = LoginState(step="code_sent")
        bot.fail(
            DeleteMessage,
            TelegramBadRequest(method=DeleteMessage(chat_id=1, message_id=1), message="too old"),
        )
        await login.on_phone(make_message(bot, PHONE), ctx, state)
        assert not scan(bot.texts, [PHONE, "99123456"])
        assert not scan(await state.get_data(), [PHONE, "99123456"])
        assert "99123456" not in await all_redis_text(redis)
        assert logged
        assert not scan(logged, [PHONE, "99123456"])


class TestCode:
    @pytest.mark.parametrize(
        ("step", "text", "cleared"),
        [
            ("signed_in", texts.LOGIN_OK, True),
            ("password_needed", texts.LOGIN_PASSWORD_NEEDED, True),
            ("code_sent", texts.LOGIN_CODE_PROMPT, False),
        ],
    )
    async def test_the_api_decides_what_comes_next(
        self,
        bot: FakeBot,
        ctx: Any,
        control: Any,
        state: Any,
        step: str,
        text: str,
        cleared: bool,
    ) -> None:
        await state.set_state(LoginFlow.code)
        control.login_code.return_value = LoginState(step=step)
        await login.on_code(make_message(bot, CODE), ctx, state)
        control.login_code.assert_awaited_once_with(CODE)
        assert bot.texts == [text]
        assert (await state.get_state() is None) is cleared
        assert len(bot.of(DeleteMessage)) == 1

    async def test_a_failure_shows_the_escaped_and_clipped_problem(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(LoginFlow.code)
        control.login_code.return_value = LoginState(step="failed", problem="<bad> " + "p" * 500)
        await login.on_code(make_message(bot, CODE), ctx, state)
        assert "&lt;bad&gt;" in bot.texts[0]
        assert len(bot.texts[0]) < 300
        assert await state.get_state() is None

    @pytest.mark.parametrize(
        ("problem", "wait", "expected"),
        [
            ("wrong_code", None, "Код не подошёл"),
            ("flood_wait", 90, "подождать 1 мин"),
        ],
    )
    async def test_a_refused_code_is_asked_for_again(
        self,
        bot: FakeBot,
        ctx: Any,
        control: Any,
        state: Any,
        problem: str,
        wait: int | None,
        expected: str,
    ) -> None:
        await state.set_state(LoginFlow.code)
        control.login_code.return_value = LoginState(
            step="code_sent", problem=problem, wait_seconds=wait
        )
        await login.on_code(make_message(bot, CODE), ctx, state)
        assert expected in bot.texts[0]
        assert await state.get_state() == LoginFlow.code.state

    async def test_an_expired_code_ends_the_flow(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(LoginFlow.code)
        control.login_code.return_value = LoginState(step="code_sent", problem="code_expired")
        await login.on_code(make_message(bot, CODE), ctx, state)
        assert "/login" in bot.texts[0]
        assert await state.get_state() is None

    async def test_a_failure_without_a_reason_still_says_something(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.set_state(LoginFlow.code)
        control.login_code.return_value = LoginState(step="failed")
        await login.on_code(make_message(bot, CODE), ctx, state)
        assert "неизвестная причина" in bot.texts[0]

    @pytest.mark.parametrize("text", ["73941", "739411", "73 941", "abc"])
    async def test_a_code_without_separators_is_never_sent_to_the_api(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, text: str
    ) -> None:
        await state.set_state(LoginFlow.code)
        await login.on_code(make_message(bot, text), ctx, state)
        control.login_code.assert_not_called()
        assert bot.texts == [texts.LOGIN_CODE_NO_SEPARATORS]
        assert await state.get_state() is None
        assert len(bot.of(DeleteMessage)) == 1

    async def test_the_code_is_not_echoed_stored_or_logged(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any, redis: Any, logged: Any
    ) -> None:
        await state.set_state(LoginFlow.code)
        control.login_code.return_value = LoginState(step="code_sent")
        bot.fail(
            DeleteMessage,
            TelegramBadRequest(method=DeleteMessage(chat_id=1, message_id=1), message="too old"),
        )
        await login.on_code(make_message(bot, CODE), ctx, state)
        assert not scan(bot.texts, ["7 3 9", "73941"])
        assert not scan(await state.get_data(), ["7 3 9", "73941"])
        assert "7 3 9" not in await all_redis_text(redis)
        assert logged
        assert not scan(logged, ["7 3 9", "73941"])


class TestLogout:
    async def test_logout_waits_for_a_confirmation(
        self, bot: FakeBot, ctx: Any, control: Any, redis: Any
    ) -> None:
        await login.logout_command(make_message(bot, "/logout"), ctx)
        assert texts.LOGOUT_ASK in bot.texts[0]
        control.logout.assert_not_called()
        key = await anext(redis.scan_iter("confirm:*"))
        assert json.loads(await redis.get(key))["action"] == confirm.LOGOUT
