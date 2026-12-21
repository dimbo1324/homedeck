# pyright: basic
from unittest.mock import AsyncMock

import pytest
from aiogram.exceptions import TelegramNetworkError, TelegramUnauthorizedError
from aiogram.methods import GetMe
from bot_helpers import FakeBot

from homedeck_bot.token_check import check_once, verdict


class MeBot(FakeBot):
    def __init__(self, error: Exception | None) -> None:
        super().__init__()
        self.error = error

    async def get_me(self, *args, **kwargs):  # type: ignore[override]
        if self.error is not None:
            raise self.error
        return object()


@pytest.mark.parametrize(
    ("error", "expected"),
    [
        (None, "valid"),
        (TelegramUnauthorizedError(GetMe(), "Unauthorized"), "rejected"),
        (TelegramNetworkError(GetMe(), "down"), "unknown"),
    ],
)
async def test_the_verdict_is_only_ever_one_of_three_words(error, expected) -> None:
    assert await verdict(MeBot(error)) == expected


async def test_the_verdict_goes_to_the_control_api_and_nothing_else() -> None:
    control = AsyncMock()
    found = await check_once(MeBot(None), control)
    assert found == "valid"
    control.report_bot_token.assert_awaited_once_with("valid")
