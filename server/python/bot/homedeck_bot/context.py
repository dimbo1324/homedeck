"""What every handler needs, built once at start and passed in aiogram's workflow data."""

from dataclasses import dataclass
from zoneinfo import ZoneInfo

from aiogram import Bot
from redis.asyncio import Redis

from homedeck_bot.presets import PresetStore
from homedeck_bot.stores import AlertCollapser, ConfirmationStore, ConversationStore, TokenStore
from homedeck_common.clients import AgentClient, ControlApiClient
from homedeck_common.settings import ServerConfig


@dataclass(slots=True)
class BotContext:
    bot: Bot
    config: ServerConfig
    tz: ZoneInfo
    owners: tuple[int, ...]
    control: ControlApiClient
    agent: AgentClient
    redis: Redis
    confirmations: ConfirmationStore
    search_pages: TokenStore
    questions: TokenStore
    conversations: ConversationStore
    alerts: AlertCollapser
    presets: PresetStore

    def api(self, user_id: int) -> ControlApiClient:
        return self.control.for_actor(f"tg:{user_id}")

    def agent_for(self, user_id: int) -> AgentClient:
        return self.agent.for_actor(f"tg:{user_id}")
