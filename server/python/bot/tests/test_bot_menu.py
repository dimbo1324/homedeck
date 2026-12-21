from typing import Any

import pytest
from aiogram.types import InlineKeyboardMarkup
from bot_helpers import (
    FakeBot,
    ask_response,
    chat_view,
    make_callback,
    make_message,
    status_report,
)
from common_helpers import Logs

from homedeck_bot import texts
from homedeck_bot.dispatcher import COMMAND_NAMES
from homedeck_bot.handlers import common, menu
from homedeck_bot.keyboards import MenuCb, choices_kb, group_kb, home_kb
from homedeck_bot.menu_tree import (
    CHOICES,
    GROUP_ITEMS,
    HOME,
    HOME_ENTRIES,
    LOG_SERVICES,
    all_ids,
    parent_of,
)
from homedeck_bot.observed import button_name
from homedeck_bot.states import LoginFlow, MenuFlow
from homedeck_common.api import LogLines, SearchHit, SearchPage


def data_of(markup: Any) -> list[str]:
    assert isinstance(markup, InlineKeyboardMarkup)
    return [button.callback_data or "" for row in markup.inline_keyboard for button in row]


async def press(bot: FakeBot, ctx: Any, state: Any, item: str, arg: str = "") -> None:
    await menu.on_menu_button(make_callback(bot, "mn"), MenuCb(item=item, arg=arg), ctx, state)


class TestTree:
    def test_ids_are_unique_and_named_for_the_log(self) -> None:
        ids = all_ids()
        assert len(ids) == len(set(ids))
        for item in ids:
            assert button_name(MenuCb(item=item).pack()) == f"menu.{item}"

    def test_every_id_has_a_label_and_every_group_a_title_and_a_hint(self) -> None:
        for entry in HOME_ENTRIES:
            assert entry in texts.MENU_GROUP_TITLES
        for group, items in GROUP_ITEMS.items():
            assert group in texts.MENU_GROUP_TITLES
            assert group in texts.MENU_GROUP_HINTS
            for item in items:
                assert item in texts.MENU_ITEM_LABELS
        assert set(texts.MENU_ITEM_LABELS) == {i for items in GROUP_ITEMS.values() for i in items}

    def test_every_command_of_the_bot_is_an_entry_of_the_menu(self) -> None:
        reachable = set(all_ids())
        assert COMMAND_NAMES - {"start", "menu"} <= reachable

    def test_every_leaf_has_an_action_and_every_choice_belongs_to_a_leaf(self) -> None:
        leaves = {item for items in GROUP_ITEMS.values() for item in items}
        assert set(menu.ACTIONS) | set(CHOICES) == leaves
        assert not set(menu.ACTIONS) & set(CHOICES)
        for item in leaves:
            assert parent_of(item) in GROUP_ITEMS

    def test_callback_data_fits_the_limit(self) -> None:
        markups = [home_kb(), *(group_kb(group) for group in GROUP_ITEMS)]
        markups += [choices_kb(item) for item in CHOICES]
        for markup in markups:
            for data in data_of(markup):
                assert len(data.encode()) <= 64

    def test_logs_offers_the_services_the_control_api_allows(self) -> None:
        assert CHOICES["logs"].options == LOG_SERVICES
        assert "control-api" in LOG_SERVICES


class TestNavigation:
    async def test_the_command_sends_the_home_with_every_group(
        self, bot: FakeBot, message: Any
    ) -> None:
        await menu.menu_command(message)
        assert bot.texts == [texts.MENU_HOME]
        assert data_of(bot.sent[0].reply_markup) == [f"mn:{entry}:" for entry in HOME_ENTRIES]

    async def test_start_and_help_lead_to_the_menu(
        self, bot: FakeBot, message: Any, state: Any
    ) -> None:
        await common.start(message, state)
        await common.help_command(message)
        for sent in bot.sent:
            assert data_of(sent.reply_markup) == ["mn:home:"]
        assert "/menu" in texts.START
        assert "/menu" in texts.HELP

    async def test_a_group_replaces_the_menu_message_and_has_a_way_back(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        await press(bot, ctx, state, "search_ask")
        assert bot.sent == []
        assert texts.MENU_GROUP_TITLES["search_ask"] in str(bot.edits[0].text)
        assert data_of(bot.edits[0].reply_markup) == ["mn:search:", "mn:ask:", "mn:home:"]

    async def test_back_returns_to_the_home(self, bot: FakeBot, ctx: Any, state: Any) -> None:
        await press(bot, ctx, state, HOME)
        assert bot.edits[0].text == texts.MENU_HOME

    async def test_the_prompts_entry_opens_the_list_in_place_with_a_way_back(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        await press(bot, ctx, state, "prompts")
        assert data_of(bot.edits[0].reply_markup)[-1] == "mn:home:"

    async def test_a_choice_screen_has_the_options_and_a_way_back_to_its_group(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        await press(bot, ctx, state, "hot")
        assert data_of(bot.edits[0].reply_markup) == [
            "mn:hot:day",
            "mn:hot:week",
            "mn:hot:month",
            "mn:stats:",
        ]

    async def test_an_unknown_button_is_said_so(self, bot: FakeBot, ctx: Any, state: Any) -> None:
        await press(bot, ctx, state, "gone_button")
        assert bot.answers[0].text == texts.MENU_UNKNOWN
        assert bot.answers[0].show_alert is True

    async def test_a_button_whose_message_is_gone_is_stale(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        query = make_callback(bot, "mn")
        object.__setattr__(query, "message", None)
        await menu.on_menu_button(query, MenuCb(item="status"), ctx, state)
        assert bot.answers[0].text == texts.STALE_BUTTON


class TestActionsRunTheCommandsHandlers:
    async def test_status_runs_what_the_command_runs(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.status.return_value = status_report()
        await press(bot, ctx, state, "status")
        assert texts.STATUS_TITLE in bot.texts[0]
        assert bot.edits == []

    async def test_hot_with_a_period_asks_the_agent(
        self, bot: FakeBot, ctx: Any, state: Any, agent: Any
    ) -> None:
        agent.hot_topics.return_value = []
        await press(bot, ctx, state, "hot", "day")
        agent.hot_topics.assert_awaited_once_with({"period": "last day", "k": 10})

    async def test_a_choice_nobody_offered_is_refused(
        self, bot: FakeBot, ctx: Any, state: Any, agent: Any, control: Any
    ) -> None:
        await press(bot, ctx, state, "hot", "year")
        await press(bot, ctx, state, "logs", "not-a-service")
        await press(bot, ctx, state, "trim", "99")
        assert bot.texts == [texts.MENU_UNKNOWN] * 3
        agent.hot_topics.assert_not_called()
        control.logs.assert_not_called()

    async def test_logs_for_a_chosen_service(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.logs.return_value = LogLines(service="collector", lines=["one"])
        await press(bot, ctx, state, "logs", "collector")
        control.logs.assert_awaited_once_with("collector", 30)

    async def test_trim_keeps_its_confirmation(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await press(bot, ctx, state, "trim", "25")
        control.trim.assert_not_called()
        assert "25%" in bot.texts[0]
        assert data_of(bot.sent[0].reply_markup)[0].startswith("cf:")

    async def test_logout_keeps_its_confirmation(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await press(bot, ctx, state, "logout")
        control.logout.assert_not_called()
        assert texts.LOGOUT_ASK in bot.texts[0]

    async def test_pause_and_resume_act_on_the_whole_collector(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await press(bot, ctx, state, "pause")
        await press(bot, ctx, state, "resume")
        control.pause.assert_awaited_once_with()
        control.resume.assert_awaited_once_with()
        assert bot.texts == [texts.PAUSE_ALL, texts.RESUME_ALL]

    async def test_login_starts_its_dialogue(self, bot: FakeBot, ctx: Any, state: Any) -> None:
        await press(bot, ctx, state, "login")
        assert await state.get_state() == LoginFlow.phone.state
        assert bot.texts == [texts.LOGIN_PHONE_PROMPT]

    async def test_chats_and_digest(self, bot: FakeBot, ctx: Any, state: Any, control: Any) -> None:
        control.list_chats.return_value = [chat_view()]
        await press(bot, ctx, state, "chats")
        await press(bot, ctx, state, "digest")
        control.build_digest.assert_awaited_once()
        assert bot.texts[-1] == texts.DIGEST_BUILD_STARTED

    async def test_help(self, bot: FakeBot, ctx: Any, state: Any) -> None:
        await press(bot, ctx, state, "help")
        assert bot.texts == [texts.HELP]


class TestDialogues:
    @pytest.mark.parametrize(
        ("item", "flow", "prompt"),
        [
            ("search", MenuFlow.search, texts.MENU_ASK_SEARCH),
            ("ask", MenuFlow.ask, texts.MENU_ASK_QUESTION),
            ("add", MenuFlow.add, texts.MENU_ASK_CHAT),
        ],
    )
    async def test_an_action_with_an_argument_asks_for_it(
        self, bot: FakeBot, ctx: Any, state: Any, item: str, flow: Any, prompt: str
    ) -> None:
        await press(bot, ctx, state, item)
        assert await state.get_state() == flow.state
        assert bot.texts == [prompt]
        assert "/cancel" in prompt

    async def test_the_search_text_runs_the_search_command_code(
        self, bot: FakeBot, ctx: Any, state: Any, agent: Any
    ) -> None:
        await press(bot, ctx, state, "search")
        agent.search_messages.return_value = SearchPage(hits=[])
        await menu.on_search_text(make_message(bot, "bank fees | last week"), ctx, state)
        agent.search_messages.assert_awaited_once_with(
            {"query": "bank fees", "limit": 50, "hide_duplicates": True, "period": "last week"}
        )
        assert await state.get_state() is None
        assert bot.texts[-1] == texts.SEARCH_EMPTY

    async def test_the_question_starts_a_new_conversation(
        self, bot: FakeBot, ctx: Any, state: Any, agent: Any
    ) -> None:
        await ctx.conversations.set(1, "old")
        await press(bot, ctx, state, "ask")
        agent.ask.return_value = ask_response()
        await menu.on_question_text(make_message(bot, "how to open an account"), ctx, state)
        request = agent.ask.call_args.args[0]
        assert (request.question, request.conversation_id) == ("how to open an account", None)
        assert await state.get_state() is None

    async def test_the_chat_reference_adds_a_chat(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        control.add_chat.return_value = chat_view()
        await press(bot, ctx, state, "add")
        await menu.on_chat_text(make_message(bot, "@example_chat"), ctx, state)
        assert control.add_chat.call_args.args[0].reference == "@example_chat"
        assert texts.ADD_DONE in bot.texts[-1]

    async def test_a_wrong_reference_is_explained_and_ends_the_dialogue(
        self, bot: FakeBot, ctx: Any, state: Any, control: Any
    ) -> None:
        await press(bot, ctx, state, "add")
        await menu.on_chat_text(make_message(bot, "not a chat"), ctx, state)
        assert bot.texts[-1] == texts.ADD_BAD_REFERENCE
        control.add_chat.assert_not_called()
        assert await state.get_state() is None

    async def test_cancel_ends_a_dialogue_and_the_menu_offers_it(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        await press(bot, ctx, state, "search")
        await common.cancel(make_message(bot, "/cancel"), state)
        assert bot.texts[-1] == texts.CANCELLED
        assert await state.get_state() is None
        await press(bot, ctx, state, "cancel")
        assert bot.texts[-1] == texts.NOTHING_TO_CANCEL

    async def test_the_words_of_a_search_reach_no_log_line(
        self, bot: FakeBot, ctx: Any, state: Any, agent: Any, logs: Logs
    ) -> None:
        logs.start("bot")
        agent.search_messages.return_value = SearchPage(hits=[SearchHit.model_validate(_hit())])
        await menu.on_search_text(make_message(bot, "SECRETWORDS"), ctx, state)
        assert "SECRETWORDS" not in str(logs.lines())


def _hit() -> dict[str, Any]:
    return {
        "chat_id": 1,
        "chat_title": "Public chat",
        "msg_id": 1,
        "date": "2026-12-20T15:04:05Z",
        "link": None,
        "snippet": "s",
        "score": 1.0,
    }
