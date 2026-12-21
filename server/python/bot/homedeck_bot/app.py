"""Service skeleton (conventions): logging, environment and `server.toml`, Postgres, bus,
health, heartbeat, work loops, wait for the shutdown signal, finish within the grace period."""

import asyncio
import contextlib
from functools import partial
from typing import Any

import asyncpg
import httpx
from aiogram import Bot, Dispatcher
from aiogram.client.default import DefaultBotProperties
from aiogram.enums import ParseMode
from aiogram.exceptions import TelegramAPIError
from aiogram.fsm.storage.redis import RedisStorage
from aiogram.types import MenuButtonCommands
from redis.asyncio import Redis

from homedeck_bot import __version__, token_check
from homedeck_bot.consumers import ALERT_SPEC, DIGEST_SPEC, AlertHandler, DigestHandler
from homedeck_bot.context import BotContext
from homedeck_bot.digest.publisher import DigestPublisher
from homedeck_bot.digest.telegraph import TelegraphClient
from homedeck_bot.dispatcher import ALLOWED_UPDATES, COMMANDS, build_dispatcher
from homedeck_bot.presets import PresetStore
from homedeck_bot.stores import (
    ASK_TTL,
    SEARCH_TTL,
    AlertCollapser,
    ConfirmationStore,
    ConversationStore,
    TokenStore,
)
from homedeck_bot.whats_new import announce
from homedeck_common import db, health, heartbeat
from homedeck_common.bus import Bus, HandlerRetry, run_consumer
from homedeck_common.clients import AgentClient, ControlApiClient
from homedeck_common.errors import CommonError
from homedeck_common.logging import get_logger
from homedeck_common.settings import SecretNames, ServerConfig, ServiceEnv
from homedeck_common.shutdown import install_signal_handlers, run_until_stopped

SERVICE = "bot"
FSM_TTL = 24 * 3600

log = get_logger(__name__)


async def _poll(dispatcher: Dispatcher, bot: Bot, stop: asyncio.Event) -> None:
    polling = asyncio.create_task(
        dispatcher.start_polling(bot, handle_signals=False, allowed_updates=ALLOWED_UPDATES)  # pyright: ignore[reportUnknownMemberType]
    )
    waiter = asyncio.create_task(stop.wait())
    try:
        await asyncio.wait({polling, waiter}, return_when=asyncio.FIRST_COMPLETED)
        if polling.done():
            polling.result()
            return
        await dispatcher.stop_polling()
        await polling
    finally:
        waiter.cancel()
        if not polling.done():
            polling.cancel()


async def _prepare_bot(bot: Bot) -> None:
    try:
        await bot.delete_webhook(drop_pending_updates=False)
        await bot.set_my_commands(COMMANDS)
        await bot.set_chat_menu_button(menu_button=MenuButtonCommands())
    except TelegramAPIError as error:
        log.warning("could not prepare the bot", error_type=type(error).__name__)


async def _announce_update(pool: "asyncpg.Pool[Any]", bot: Bot, owners: tuple[int, ...]) -> None:
    try:
        await announce(pool, bot, owners)
    except (asyncpg.PostgresError, OSError, HandlerRetry) as error:
        log.warning("could not announce the update", error_type=type(error).__name__)


async def run() -> int:
    env = ServiceEnv.from_env(SERVICE)
    config = ServerConfig.load(env.paths.server_toml())
    owners = tuple(config.owner.telegram_ids)
    if not owners:
        log.error("owner.telegram_ids is empty in server.toml: nobody could use the bot")
        return 2
    stop = asyncio.Event()
    install_signal_handlers(stop)

    pool = await db.connect_pool(env.postgres(), stop)
    bus = await Bus.connect(env.nats, SERVICE, stop)
    redis = Redis.from_url(env.valkey_url, decode_responses=True)  # pyright: ignore[reportUnknownMemberType]
    storage = RedisStorage.from_url(env.valkey_url, state_ttl=FSM_TTL, data_ttl=FSM_TTL)
    http = httpx.AsyncClient()
    token = env.internal_token()
    control = ControlApiClient.create(env.control_api_url, token, actor="system", channel="bot")
    agent = AgentClient.create(env.agent_url, token, actor="system", channel="bot")
    bot = Bot(
        env.secret(SecretNames.BOT_TOKEN).expose(),
        default=DefaultBotProperties(parse_mode=ParseMode.HTML, link_preview_is_disabled=True),
    )
    ctx = BotContext(
        bot=bot,
        config=config,
        tz=config.timezone(),
        owners=owners,
        control=control,
        agent=agent,
        redis=redis,
        confirmations=ConfirmationStore(redis),
        search_pages=TokenStore(redis, "bot:search", SEARCH_TTL),
        questions=TokenStore(redis, "bot:ask", ASK_TTL),
        conversations=ConversationStore(redis),
        alerts=AlertCollapser(redis),
        presets=PresetStore(env.paths.presets_toml()),
    )
    publisher = DigestPublisher(bot, control, redis, TelegraphClient(redis, http), owners)
    dispatcher = build_dispatcher(ctx, storage, control, redis)
    sink = db.FailedJobs(pool)
    checks = [
        health.nats_check(bus),
        health.ReadinessCheck("postgres", partial(db.ping, pool)),
        health.ReadinessCheck("valkey", partial(_ping_redis, redis)),
    ]
    try:
        await _prepare_bot(bot)
        await _announce_update(pool, bot, owners)
        log.info("configured", owners=len(owners))
        return await run_until_stopped(
            stop,
            {
                "health": health.serve(env.http_addr, checks, stop),
                "heartbeat": heartbeat.run(db.PgHeartbeat(pool, __version__), SERVICE, stop),
                "digest-consumer": run_consumer(
                    bus, DIGEST_SPEC, DigestHandler(ctx, publisher, pool), sink, stop
                ),
                "alert-consumer": run_consumer(
                    bus, ALERT_SPEC, AlertHandler(ctx, pool), sink, stop
                ),
                "scheduled-publisher": publisher.run_scheduler(stop),
                "token-check": token_check.run(bot, control, stop),
                "polling": _poll(dispatcher, bot, stop),
            },
        )
    except CommonError as error:
        log.error("bot stopped on an error", error_type=type(error).__name__)  # noqa: TRY400
        return 1
    finally:
        await _close(bot, control, agent, http, redis, storage, bus, pool)


async def _ping_redis(redis: Redis) -> str | None:
    try:
        await redis.ping()  # pyright: ignore[reportUnknownMemberType]
    except Exception as error:
        return type(error).__name__
    return None


async def _close(
    bot: Bot,
    control: ControlApiClient,
    agent: AgentClient,
    http: httpx.AsyncClient,
    redis: Redis,
    storage: RedisStorage,
    bus: Bus,
    pool: "asyncpg.Pool[Any]",
) -> None:
    with contextlib.suppress(Exception):
        await bot.session.close()
    await control.aclose()
    await agent.aclose()
    await http.aclose()
    with contextlib.suppress(Exception):
        await storage.close()
    with contextlib.suppress(Exception):
        await redis.aclose()
    await bus.close()
    await pool.close()
