"""The aiogram dispatcher: owner-only access, the routers in their order, and the error
handlers. The plain-text catch-all (`ask`) must be included last."""

from aiogram import Dispatcher, F, Router
from aiogram.enums import ChatType
from aiogram.filters import ExceptionTypeFilter
from aiogram.fsm.storage.base import BaseStorage
from aiogram.types import BotCommand
from redis.asyncio import Redis

from homedeck_bot.access import OwnerOnlyMiddleware
from homedeck_bot.context import BotContext
from homedeck_bot.errors import on_api_error, on_unexpected_error
from homedeck_bot.handlers import (
    ask,
    backup,
    chats,
    cleanup,
    common,
    confirm,
    digests,
    export,
    interests,
    jobs,
    login,
    menu,
    prompts,
    reports,
    search,
    settings,
    status,
)
from homedeck_bot.handlers import storage as parts_handlers
from homedeck_bot.observed import CommandLogMiddleware
from homedeck_common.clients import ControlApiClient
from homedeck_common.errors import ApiError

ALLOWED_UPDATES = ["message", "callback_query"]

COMMANDS = [
    BotCommand(command="menu", description="Меню: все действия кнопками"),
    BotCommand(command="prompts", description="Готовые запросы"),
    BotCommand(command="status", description="Состояние сервера"),
    BotCommand(command="chats", description="Чаты и управление"),
    BotCommand(command="add", description="Добавить чат"),
    BotCommand(command="pause", description="Пауза сбора"),
    BotCommand(command="resume", description="Продолжить сбор"),
    BotCommand(command="search", description="Поиск по архиву"),
    BotCommand(command="ask", description="Вопрос агенту"),
    BotCommand(command="hot", description="Горячие темы"),
    BotCommand(command="digest", description="Собрать дайджест"),
    BotCommand(command="digests", description="Дайджесты и режим"),
    BotCommand(command="jobs", description="Расписание задач"),
    BotCommand(command="media", description="Очереди медиа и ссылок"),
    BotCommand(command="usage", description="Расход LLM"),
    BotCommand(command="spending", description="Токены за сегодня и лимиты"),
    BotCommand(command="interests", description="Профиль интересов"),
    BotCommand(command="login", description="Вход в Telegram"),
    BotCommand(command="logs", description="Лог сервиса"),
    BotCommand(command="report", description="Отчёты системы"),
    BotCommand(command="backup", description="Резервная копия сейчас"),
    BotCommand(command="export", description="Заметки для Obsidian"),
    BotCommand(command="storage", description="Диски хранилища"),
    BotCommand(command="cleanup", description="Удалить данные системы"),
    BotCommand(command="settings", description="Настройки"),
    BotCommand(command="help", description="Справка"),
]

# Every command a handler answers; the ones after the menu are not offered in it.
COMMAND_NAMES = frozenset(item.command for item in COMMANDS) | {"start", "cancel", "logout", "trim"}


def build_dispatcher(
    ctx: BotContext, storage: BaseStorage, control: ControlApiClient, redis: Redis
) -> Dispatcher:
    """Once per process: the routers are modules' own, and aiogram attaches a router only once."""
    dispatcher = Dispatcher(storage=storage, ctx=ctx)
    dispatcher.update.outer_middleware(OwnerOnlyMiddleware(frozenset(ctx.owners), control, redis))
    dispatcher.update.outer_middleware(CommandLogMiddleware(COMMAND_NAMES))
    routers: list[Router] = [
        common.router,
        menu.router,
        cleanup.router,
        parts_handlers.router,
        backup.router,
        export.router,
        reports.router,
        prompts.router,
        login.router,
        chats.router,
        digests.router,
        settings.router,
        interests.router,
        jobs.router,
        status.router,
        search.router,
        confirm.router,
        ask.router,
    ]
    for router in routers:
        router.message.filter(F.chat.type == ChatType.PRIVATE)
        dispatcher.include_router(router)
    dispatcher.errors.register(on_api_error, ExceptionTypeFilter(ApiError))
    dispatcher.errors.register(on_unexpected_error)
    return dispatcher
