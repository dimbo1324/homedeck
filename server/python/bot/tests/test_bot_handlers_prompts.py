import os
from pathlib import Path
from typing import Any

import pytest
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, ask_response, make_callback, make_message
from common_helpers import Logs

from homedeck_bot import texts
from homedeck_bot.handlers import prompts
from homedeck_bot.keyboards import PresetCb, presets_kb
from homedeck_bot.presets import Preset, PresetStore
from homedeck_common.api import AskRequest

PROMPT = "Сделай отчёт за неделю со ссылками. SECRETPROMPT"


def block(preset_id: str, title: str, group: str | None = None, prompt: str = PROMPT) -> str:
    grouped = f'group = "{group}"\n' if group else ""
    return f'[[preset]]\nid = "{preset_id}"\ntitle = "{title}"\n{grouped}prompt = "{prompt}"\n'


@pytest.fixture
def presets_file(tmp_path: Path, ctx: Any) -> Path:
    path = tmp_path / "presets.toml"
    path.write_text(block("week", "Report", "Main") + block("scams", "Scams", "Main"), "utf-8")
    ctx.presets = PresetStore(path)
    return path


def rewrite(path: Path, text: str) -> None:
    path.write_text(text, encoding="utf-8")
    stamp = path.stat().st_mtime_ns + 5
    os.utime(path, ns=(stamp, stamp))


def buttons(markup: Any) -> list[str]:
    assert isinstance(markup, InlineKeyboardMarkup)
    return [button.callback_data or "" for row in markup.inline_keyboard for button in row]


class TestList:
    async def test_the_command_lists_presets_by_group_with_one_button_each(
        self, bot: FakeBot, ctx: Any, presets_file: Path
    ) -> None:
        await prompts.prompts_command(make_message(bot, "/prompts"), ctx)
        assert "<b>Main</b>" in bot.texts[0]
        assert "• Report" in bot.texts[0]
        data = buttons(bot.sent[0].reply_markup)
        assert data == ["pr:run:week:0:0", "pr:run:scams:0:0"]

    async def test_no_presets_says_how_to_add_them(self, bot: FakeBot, ctx: Any) -> None:
        await prompts.prompts_command(make_message(bot, "/prompts"), ctx)
        assert texts.PROMPTS_EMPTY in bot.texts[0]
        assert "presets.toml" in bot.texts[0]

    async def test_a_changed_file_is_used_on_the_next_menu_without_a_restart(
        self, bot: FakeBot, ctx: Any, presets_file: Path
    ) -> None:
        await prompts.prompts_command(make_message(bot, "/prompts"), ctx)
        rewrite(presets_file, block("new_one", "Brand new"))
        await prompts.prompts_command(make_message(bot, "/prompts"), ctx)
        assert "Brand new" in bot.texts[1]
        assert "Report" not in bot.texts[1]

    async def test_a_broken_file_shows_the_last_good_list_and_what_is_wrong(
        self, bot: FakeBot, ctx: Any, presets_file: Path
    ) -> None:
        await prompts.prompts_command(make_message(bot, "/prompts"), ctx)
        rewrite(presets_file, block("Bad Id", "x") + block("week", "y") * 2)
        await prompts.prompts_command(make_message(bot, "/prompts"), ctx)
        text = bot.texts[1]
        assert "не принят" in text
        assert "запись №1" in text
        assert "«week»" in text
        assert "Traceback" not in text
        assert "• Report" in text
        assert buttons(bot.sent[1].reply_markup) == ["pr:run:week:0:0", "pr:run:scams:0:0"]

    async def test_a_syntax_error_says_the_line(
        self, bot: FakeBot, ctx: Any, tmp_path: Path
    ) -> None:
        path = tmp_path / "presets.toml"
        path.write_text('[[preset]]\nid = "a"\ntitle = \n', encoding="utf-8")
        ctx.presets = PresetStore(path)
        await prompts.prompts_command(make_message(bot, "/prompts"), ctx)
        assert "строка 3" in bot.texts[0]

    async def test_a_long_list_is_paged_and_a_page_edits_the_message(
        self, bot: FakeBot, ctx: Any, tmp_path: Path
    ) -> None:
        path = tmp_path / "presets.toml"
        path.write_text("".join(block(f"p{n}", f"Title {n}") for n in range(20)), "utf-8")
        ctx.presets = PresetStore(path)
        await prompts.prompts_command(make_message(bot, "/prompts"), ctx)
        first = buttons(bot.sent[0].reply_markup)
        assert len([d for d in first if d.startswith("pr:run")]) == prompts.PER_PAGE
        assert "pr:page::1:0" in first
        await prompts.on_preset_button(
            make_callback(bot, "pr"), PresetCb(action="page", page=1), ctx
        )
        second = buttons(bot.edits[0].reply_markup)
        assert "pr:run:p8:1:0" in second
        assert "pr:page::0:0" in second
        assert "pr:page::2:0" in second

    async def test_in_the_menu_the_list_has_a_way_back(
        self, bot: FakeBot, ctx: Any, presets_file: Path
    ) -> None:
        await prompts.show_prompts(make_message(bot), ctx, in_menu=True, edit=True)
        assert buttons(bot.edits[0].reply_markup)[-1] == "mn:home:"


class TestPress:
    async def test_a_press_asks_the_agent_once_with_the_prompt_in_a_new_conversation(
        self, bot: FakeBot, ctx: Any, agent: Any, presets_file: Path
    ) -> None:
        await ctx.conversations.set(1, "old")
        agent.ask.return_value = ask_response()
        await prompts.on_preset_button(
            make_callback(bot, "pr"), PresetCb(action="run", id="week"), ctx
        )
        agent.ask.assert_awaited_once()
        request: AskRequest = agent.ask.call_args.args[0]
        assert request.question == PROMPT
        assert request.conversation_id is None
        assert request.fresh is False
        agent.for_actor.assert_called_with("tg:1")
        assert await ctx.conversations.get(1) == "conv-1"

    async def test_it_says_which_preset_runs_and_then_renders_the_answer(
        self, bot: FakeBot, ctx: Any, agent: Any, presets_file: Path
    ) -> None:
        agent.ask.return_value = ask_response()
        await prompts.on_preset_button(
            make_callback(bot, "pr"), PresetCb(action="run", id="week"), ctx
        )
        assert bot.texts[0] == texts.PRESET_RUNNING.format(title="Report")
        assert "Open an account" in bot.texts[1]
        assert bot.answers[0].text == texts.WORKING

    async def test_a_cached_answer_still_offers_a_fresh_one(
        self, bot: FakeBot, ctx: Any, agent: Any, presets_file: Path
    ) -> None:
        agent.ask.return_value = ask_response(cached=True)
        await prompts.on_preset_button(
            make_callback(bot, "pr"), PresetCb(action="run", id="week"), ctx
        )
        assert any(data.startswith("aq:") for data in buttons(bot.sent[-1].reply_markup))

    async def test_an_id_that_is_gone_gets_a_polite_answer_and_no_question(
        self, bot: FakeBot, ctx: Any, agent: Any, presets_file: Path
    ) -> None:
        await prompts.on_preset_button(
            make_callback(bot, "pr"), PresetCb(action="run", id="removed"), ctx
        )
        assert bot.answers[0].text == texts.PRESET_GONE
        assert bot.answers[0].show_alert is True
        agent.ask.assert_not_called()
        assert bot.sent == []

    async def test_an_unknown_action_asks_nothing(
        self, bot: FakeBot, ctx: Any, agent: Any, presets_file: Path
    ) -> None:
        await prompts.on_preset_button(
            make_callback(bot, "pr"), PresetCb(action="zzz", id="week"), ctx
        )
        agent.ask.assert_not_called()

    async def test_the_prompt_is_in_no_log_line(
        self, bot: FakeBot, ctx: Any, agent: Any, presets_file: Path, logs: Logs
    ) -> None:
        logs.start("bot")
        agent.ask.return_value = ask_response()
        await prompts.on_preset_button(
            make_callback(bot, "pr"), PresetCb(action="run", id="week"), ctx
        )
        assert "SECRETPROMPT" not in str(logs.lines())


class TestCallbackData:
    def test_every_button_fits_the_limit_even_with_the_longest_id(self) -> None:
        longest = Preset("x" * 24, "t", "p")
        markup = presets_kb([longest] * 30, page=11, per_page=8, in_menu=True)
        for row in markup.inline_keyboard:
            for button in row:
                assert len((button.callback_data or "").encode()) <= 64

    def test_the_id_is_all_a_press_carries(self) -> None:
        data = PresetCb(action="run", id="week", page=2, menu=True).pack()
        assert data == "pr:run:week:2:1"
        assert PresetCb.unpack(data).id == "week"
