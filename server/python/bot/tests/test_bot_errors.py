import pytest
from aiogram.types import ErrorEvent
from bot_helpers import FakeBot, make_callback, make_message, make_update

from homedeck_bot import texts
from homedeck_bot.errors import api_error_text, on_api_error, on_unexpected_error
from homedeck_common.errors import ApiError


class TestText:
    @pytest.mark.parametrize("code", sorted(texts.API_ERRORS))
    def test_every_code_has_a_russian_line(self, code: str) -> None:
        text = api_error_text(ApiError(500, code, "detail"))
        assert text.startswith(texts.API_ERRORS[code])

    @pytest.mark.parametrize("code", ["bad_request", "conflict", "upstream"])
    def test_these_codes_show_the_servers_detail_cut_short(self, code: str) -> None:
        text = api_error_text(ApiError(400, code, "x" * 500))
        assert text.endswith("…") and len(text) < 300

    @pytest.mark.parametrize("code", ["not_found", "internal", "unavailable", "forbidden"])
    def test_other_codes_never_echo_the_server_message(self, code: str) -> None:
        assert "secret-detail" not in api_error_text(ApiError(500, code, "secret-detail"))

    def test_an_unknown_code_is_a_generic_server_error(self) -> None:
        assert api_error_text(ApiError(500, "brand_new", "x")) == texts.API_ERRORS["internal"]


class TestHandlers:
    async def test_an_api_error_in_a_message_handler_is_answered_briefly(
        self, bot: FakeBot
    ) -> None:
        event = ErrorEvent(
            update=make_update(message=make_message(bot, "/status")),
            exception=ApiError(503, "collector_unavailable", "x"),
        )
        assert await on_api_error(event, bot) is True
        assert bot.texts == [texts.API_ERRORS["collector_unavailable"]]

    async def test_the_message_is_escaped(self, bot: FakeBot) -> None:
        event = ErrorEvent(
            update=make_update(message=make_message(bot, "/x")),
            exception=ApiError(400, "bad_request", "<b>&"),
        )
        await on_api_error(event, bot)
        assert "&lt;b&gt;&amp;" in bot.texts[0]

    async def test_in_a_callback_it_is_an_alert_toast(self, bot: FakeBot) -> None:
        event = ErrorEvent(
            update=make_update(callback=make_callback(bot, "x")),
            exception=ApiError(404, "not_found", "x"),
        )
        await on_api_error(event, bot)
        assert bot.sent == []
        assert (
            bot.answers[0].show_alert is True
            and bot.answers[0].text == texts.API_ERRORS["not_found"]
        )

    async def test_other_exceptions_are_not_its_business(self, bot: FakeBot) -> None:
        event = ErrorEvent(update=make_update(message=make_message(bot)), exception=ValueError("x"))
        assert await on_api_error(event, bot) is False
        assert bot.calls == []

    async def test_an_unexpected_error_says_internal_error_and_nothing_else(
        self, bot: FakeBot
    ) -> None:
        event = ErrorEvent(
            update=make_update(message=make_message(bot)), exception=RuntimeError("token=SECRET")
        )
        assert await on_unexpected_error(event, bot) is True
        assert bot.texts == [texts.INTERNAL_ERROR]
        assert "SECRET" not in bot.texts[0]

    async def test_an_update_without_a_chat_is_survived(self, bot: FakeBot) -> None:
        from aiogram.types import Update

        event = ErrorEvent(update=Update(update_id=1), exception=ApiError(500, "internal", "x"))
        assert await on_api_error(event, bot) is True
        assert bot.calls == []
