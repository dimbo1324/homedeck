from collections.abc import AsyncIterator
from typing import Any

import pytest
import respx
from fakeredis import FakeAsyncRedis

from bot_helpers import (
    FakeBot,
    make_agent,
    make_control,
    make_ctx,
    make_message,
    make_state,
)
from homedeck_bot.context import BotContext


@pytest.fixture
async def redis() -> AsyncIterator[Any]:
    client = FakeAsyncRedis(decode_responses=True)
    yield client
    await client.aclose()


@pytest.fixture
def bot() -> FakeBot:
    return FakeBot()


@pytest.fixture
def control() -> Any:
    return make_control()


@pytest.fixture
def agent() -> Any:
    return make_agent()


@pytest.fixture
def ctx(bot: FakeBot, redis: Any, control: Any, agent: Any) -> BotContext:
    return make_ctx(bot, redis, control, agent)


@pytest.fixture
def state() -> Any:
    return make_state()


@pytest.fixture
def message(bot: FakeBot) -> Any:
    return make_message(bot)


@pytest.fixture
def no_network(respx_mock: respx.MockRouter) -> respx.MockRouter:
    """Any HTTP request a test did not mock fails loudly."""
    return respx_mock
