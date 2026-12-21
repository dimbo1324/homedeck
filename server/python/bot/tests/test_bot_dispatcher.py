"""The whole dispatcher, as the running bot has it. aiogram attaches a router to one
dispatcher only, so it is built once, by the one test that feeds it updates."""

from datetime import UTC, datetime
from pathlib import Path
from typing import Any, cast

from aiogram import Dispatcher
from aiogram.filters import Command
from aiogram.fsm.storage.memory import MemoryStorage
from aiogram.methods import EditMessageText, SendMessage
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import (
    FakeBot,
    ask_response,
    chat_view,
    make_callback,
    make_message,
    make_update,
    settings_view,
    status_report,
)
from common_helpers import Logs

from homedeck_bot import texts
from homedeck_bot.context import BotContext
from homedeck_bot.dispatcher import COMMAND_NAMES, COMMANDS, build_dispatcher
from homedeck_bot.menu_tree import all_ids
from homedeck_bot.presets import PresetStore
from homedeck_common.api import (
    BackupResult,
    CleanupOverview,
    CleanupTarget,
    CleanupTargetView,
    DigestModeView,
    InterestsView,
    LogLines,
    MarkdownExportResult,
    MediaQueues,
    MorningReport,
    RateResponse,
    Rating,
    SearchPage,
    SpendingReport,
    StorageOverview,
    StorageSwitchPlan,
    StorageSwitchResult,
    UsageReport,
    Verdict,
    WeeklyReport,
)
from homedeck_common.settings import DigestMode

STRANGER = 99
PROMPT = "Отчёт за неделю со ссылками. SECRETPROMPT"
PRESETS = (
    f'[[preset]]\nid = "week"\ntitle = "Report"\nprompt = "{PROMPT}"\n'
    '[[preset]]\nid = "scams"\ntitle = "Scams"\nprompt = "Warnings."\n'
)


def wire_services(control: Any, agent: Any) -> None:
    """Answers for everything a button of the menu may ask, so a walk reaches each handler."""
    control.status.return_value = status_report()
    control.list_chats.return_value = [chat_view()]
    control.jobs.return_value = []
    control.media_queues.return_value = MediaQueues()
    control.usage.return_value = UsageReport.model_validate(
        {"from": "2026-12-20T15:04:05Z", "to": "2026-12-20T15:04:05Z", "rows": []}
    )
    control.spending.return_value = SpendingReport(
        at=datetime(2026, 12, 21, 7, 0, tzinfo=UTC),
        day="2026-12-21",
        zone="UTC",
        warn_percent=80,
    )
    control.digest_mode.return_value = DigestModeView(
        mode=DigestMode.MANUAL, auto_publish_after_hours=6
    )
    control.list_digests.return_value = []
    control.settings.return_value = settings_view()
    control.interests.return_value = InterestsView(threshold=0.4)
    control.logs.return_value = LogLines(service="bot", lines=["one"])
    control.cleanup_overview.return_value = CleanupOverview(
        targets=[
            CleanupTargetView(target=target, bytes=1024, items=2, effect="x")
            for target in CleanupTarget
        ]
    )
    control.storage_overview.return_value = StorageOverview.model_validate(
        {
            "installation": "inst",
            "parts": [
                {
                    "number": 1,
                    "host_path": "C:/data",
                    "attached": True,
                    "online": True,
                    "active_for": ["archive"],
                    "chats": 2,
                    "messages": 10,
                    "bytes": 2048,
                },
                {
                    "number": 2,
                    "host_path": "E:/two",
                    "attached": True,
                    "online": True,
                    "active_for": [],
                    "chats": 0,
                    "messages": 0,
                    "bytes": 0,
                },
            ],
            "busy": False,
        }
    )
    control.storage_prepare.return_value = StorageSwitchPlan.model_validate(
        {
            "token": "TOKEN0123456789ABCDEFGHJK",
            "expires_at": "2026-12-21T12:10:00Z",
            "number": 2,
            "kinds": ["archive"],
            "consequences": ["recent_months_are_copied"],
        }
    )
    control.storage_run.return_value = StorageSwitchResult.model_validate(
        {
            "outcome": "ok",
            "number": 2,
            "took_s": 1.0,
            "steps": [{"kind": "archive", "outcome": "ok", "chats": 2, "files": 3, "bytes": 10}],
        }
    )
    control.backup_now.return_value = BackupResult.model_validate(
        {
            "id": "2026-12-21T03-00-00Z",
            "folder": "/data/backups/postgres/x",
            "volumes": [{"number": 1, "file": "a.zip", "bytes": 10, "sha256": "ab"}],
            "pieces": 1,
            "rows": 1,
            "bytes": 10,
            "took_s": 1.0,
            "kept": 1,
            "logs": {"outcome": "skipped"},
        }
    )
    control.export_markdown.return_value = MarkdownExportResult(written=2, unchanged=1, failed=0)
    control.morning_report.return_value = MorningReport(
        at=datetime(2026, 12, 21, 7, 0, tzinfo=UTC), verdict=Verdict.FINE
    )
    control.weekly_report.return_value = WeeklyReport(
        at=datetime(2026, 12, 21, 7, 0, tzinfo=UTC),
        week_from=datetime(2026, 12, 14, 7, 0, tzinfo=UTC),
        week_to=datetime(2026, 12, 21, 7, 0, tzinfo=UTC),
        history_days=3,
        enough_history=False,
    )
    agent.hot_topics.return_value = []
    agent.search_messages.return_value = SearchPage(hits=[])
    agent.ask.return_value = ask_response()
    agent.rate_answer.return_value = RateResponse(answer_id=41, rating=Rating.UP)


def markup_of(call: object) -> InlineKeyboardMarkup | None:
    markup = getattr(call, "reply_markup", None)
    return markup if isinstance(markup, InlineKeyboardMarkup) else None


async def walk_menu(
    dispatcher: Dispatcher, bot: FakeBot, markup: InlineKeyboardMarkup, seen: set[str]
) -> None:
    """Presses every button reachable from `markup`, depth first. A press that makes the bot do
    nothing at all fell through every handler; one that makes it say the bot broke is a bug."""
    for row in markup.inline_keyboard:
        for button in row:
            data = button.callback_data
            assert data is not None, button.text
            assert len(data.encode()) <= 64, data
            if data in seen or data == "noop":
                continue
            seen.add(data)
            before = len(bot.calls)
            await dispatcher.feed_update(bot, make_update(callback=make_callback(bot, data)))
            made = bot.calls[before:]
            assert made, f"{data} fell through every handler"
            for call in made:
                if isinstance(call, SendMessage):
                    assert call.text not in {texts.INTERNAL_ERROR, texts.MENU_UNKNOWN}, data
            await dispatcher.feed_update(bot, make_update(message=make_message(bot, "/cancel")))
            edited = [call for call in made if isinstance(call, EditMessageText)]
            nested = markup_of(edited[-1]) if edited else None
            if nested is not None:
                await walk_menu(dispatcher, bot, nested, seen)


async def test_a_stranger_gets_no_reply_from_the_bot_and_the_owner_does(
    bot: FakeBot,
    ctx: BotContext,
    control: Any,
    agent: Any,
    redis: Any,
    logs: Logs,
    tmp_path: Path,
) -> None:
    presets_file = tmp_path / "presets.toml"
    presets_file.write_text(PRESETS, encoding="utf-8")
    ctx.presets = PresetStore(presets_file)
    wire_services(control, agent)
    dispatcher = build_dispatcher(ctx, MemoryStorage(), control, redis)
    logs.start("bot")

    for update in [
        make_update(message=make_message(bot, "/help", STRANGER)),
        make_update(message=make_message(bot, "/menu", STRANGER)),
        make_update(message=make_message(bot, "/prompts", STRANGER)),
        make_update(message=make_message(bot, "a question of a stranger", STRANGER)),
        make_update(callback=make_callback(bot, "st:mode", STRANGER)),
        make_update(callback=make_callback(bot, "mn:home:", STRANGER)),
        make_update(callback=make_callback(bot, "mn:logs:bot", STRANGER)),
        make_update(callback=make_callback(bot, "pr:run:week:0:0", STRANGER)),
    ]:
        await dispatcher.feed_update(bot, update)
    assert bot.calls == []
    agent.ask.assert_not_called()
    assert not [line for line in logs.lines() if line.get("process") == "bot.command"]

    await dispatcher.feed_update(bot, make_update(message=make_message(bot, "/help")))
    assert len(bot.sent) == 1
    (done,) = [line for line in logs.lines() if line.get("process") == "bot.command"]
    assert (done["name"], done["outcome"]) == ("help", "ok")

    checks: list[Any] = [
        check.callback
        for router in dispatcher.sub_routers
        for handler in router.message.handlers
        for check in handler.filters or []
    ]
    answered = {
        str(name)
        for check in checks
        if isinstance(check, Command)
        for name in cast("Any", check).commands
    }
    assert answered == COMMAND_NAMES

    assert [command.command for command in COMMANDS[:2]] == ["menu", "prompts"]
    await walk_whole_menu(dispatcher, bot, agent, logs)


async def walk_whole_menu(dispatcher: Dispatcher, bot: FakeBot, agent: Any, logs: Logs) -> None:
    before = len(bot.calls)
    await dispatcher.feed_update(bot, make_update(message=make_message(bot, "/menu")))
    home = markup_of(bot.calls[before])
    assert home is not None
    seen: set[str] = set()
    await walk_menu(dispatcher, bot, home, seen)

    reached = {data.split(":")[1] for data in seen if data.startswith("mn:")}
    assert reached == set(all_ids())
    assert COMMAND_NAMES - {"start", "menu"} <= reached

    asked = [call.args[0].question for call in agent.ask.call_args_list]
    assert asked.count(PROMPT) == 1
    assert "Warnings." in asked

    commands = [line for line in logs.lines() if line.get("process") == "bot.command"]
    names = {(line["kind"], line["name"]) for line in commands}
    assert ("button", "menu.search") in names
    assert ("button", "menu.logs") in names
    preset_lines = [line for line in commands if line["name"] == "preset"]
    assert {line["preset"] for line in preset_lines} == {"week", "scams"}
    assert PROMPT not in str(logs.lines())
    assert "SECRETPROMPT" not in str(logs.lines())

    await run_dialogues(dispatcher, bot, agent)


async def run_dialogues(dispatcher: Dispatcher, bot: FakeBot, agent: Any) -> None:
    async def feed_text(text: str) -> None:
        await dispatcher.feed_update(bot, make_update(message=make_message(bot, text)))

    async def feed_button(data: str) -> None:
        await dispatcher.feed_update(bot, make_update(callback=make_callback(bot, data)))

    agent.search_messages.reset_mock()
    agent.ask.reset_mock()
    await feed_button("mn:search:")
    await feed_text("bank fees")
    agent.search_messages.assert_awaited_once()
    agent.ask.assert_not_called()

    await feed_button("mn:ask:")
    await feed_text("how to open an account")
    assert agent.ask.call_args.args[0].question == "how to open an account"
    assert agent.ask.call_args.args[0].conversation_id is None

    agent.ask.reset_mock()
    await feed_button("mn:search:")
    await feed_text("/cancel")
    assert bot.texts[-1] == texts.CANCELLED
    await feed_text("a plain question after the dialogue")
    assert agent.ask.call_args.args[0].question == "a plain question after the dialogue"
