import hashlib

from aiogram.types import InlineKeyboardButton, InlineKeyboardMarkup
from bot_helpers import chat_view, digest_view, item, settings_view

from homedeck_bot import keyboards as kb
from homedeck_bot import texts
from homedeck_bot.keyboards import (
    AskCb,
    ChatCb,
    ConfirmCb,
    DigestCb,
    InterestCb,
    JobCb,
    PageCb,
    SettingsCb,
)
from homedeck_common.api import ChatView, JobView, Rating
from homedeck_common.settings import DigestMode

NOW_TEXT = "2026-12-20T15:04:05Z"


def buttons(markup: InlineKeyboardMarkup | None) -> list[tuple[str, str | None]]:
    assert markup is not None
    return [(b.text, b.callback_data) for row in markup.inline_keyboard for b in row]


def rows(markup: InlineKeyboardMarkup) -> list[int]:
    return [len(row) for row in markup.inline_keyboard]


class TestChatKeys:
    def test_a_resolved_chat_is_keyed_by_its_id(self) -> None:
        chat = chat_view()
        assert kb.chat_key(chat) == "-1001234567890"
        assert kb.api_key(chat) == "-1001234567890"

    def test_an_unresolved_chat_is_keyed_by_a_hash_and_addressed_by_name(self) -> None:
        chat = chat_view(chat_id=None, reference="https://t.me/+secret", name="docs")
        assert (
            kb.chat_key(chat)
            == hashlib.sha1(b"https://t.me/+secret", usedforsecurity=False).hexdigest()[:12]
        )
        assert len(kb.chat_key(chat)) == 12
        assert kb.api_key(chat) == "docs"
        assert kb.api_key(chat_view(chat_id=None, name=None, reference="@x_chat")) == "@x_chat"

    def test_label_prefers_title_then_name_then_reference(self) -> None:
        assert kb.chat_label(chat_view()) == "Example chat"
        assert kb.chat_label(chat_view(title=None)) == "example"
        assert kb.chat_label(chat_view(title=None, name=None)) == "@example_chat"

    def test_find_by_key(self) -> None:
        chats = [chat_view(chat_id=1), chat_view(chat_id=2)]
        assert kb.find_by_key(chats, "2") is chats[1]
        assert kb.find_by_key(chats, "3") is None


class TestChatList:
    def chats(self, count: int) -> list[ChatView]:
        return [chat_view(chat_id=-100 - i, title=f"Chat {i}") for i in range(count)]

    def test_one_page_has_no_navigation(self) -> None:
        markup = kb.chats_list_kb(self.chats(3), 0)
        assert rows(markup) == [1, 1, 1]
        assert [b[0] for b in buttons(markup)] == ["Chat 0", "Chat 1", "Chat 2"]

    def test_pages_hold_eight_chats_and_navigate(self) -> None:
        chats = self.chats(20)
        first = kb.chats_list_kb(chats, 0)
        assert rows(first) == [1] * 8 + [2]
        assert buttons(first)[-1][0] == "▶" or buttons(first)[-2][0] == "1/3"
        middle = kb.chats_list_kb(chats, 1)
        assert rows(middle)[-1] == 3
        assert [b[0] for b in buttons(middle)[-3:]] == ["◀", "2/3", "▶"]
        last = kb.chats_list_kb(chats, 2)
        assert rows(last) == [1] * 4 + [2]
        assert buttons(last)[0][0] == "Chat 16"

    def test_a_page_out_of_range_is_clamped(self) -> None:
        assert buttons(kb.chats_list_kb(self.chats(20), 99))[0][0] == "Chat 16"
        assert buttons(kb.chats_list_kb(self.chats(20), -5))[0][0] == "Chat 0"

    def test_markers_for_paused_and_local_only_chats(self) -> None:
        markup = kb.chats_list_kb(
            [chat_view(paused=True), chat_view(local_only=True, chat_id=2), chat_view(chat_id=3)], 0
        )
        labels = [b[0] for b in buttons(markup)]
        assert labels[0].startswith("⏸ ")
        assert labels[1].startswith("🔒 ")
        assert labels[2] == "Example chat"

    def test_buttons_open_the_chat_on_the_same_page(self) -> None:
        data = ChatCb.unpack(buttons(kb.chats_list_kb(self.chats(20), 1))[0][1] or "")
        assert (data.action, data.key, data.page) == ("open", "-108", 1)

    def test_long_titles_are_cut(self) -> None:
        markup = kb.chats_list_kb([chat_view(title="x" * 100)], 0)
        assert len(buttons(markup)[0][0]) == 40

    def test_an_empty_list_is_an_empty_keyboard(self) -> None:
        assert kb.chats_list_kb([], 0).inline_keyboard == []


class TestChatCard:
    def actions(self, markup: InlineKeyboardMarkup) -> list[str]:
        return [ChatCb.unpack(data or "").action for _, data in buttons(markup)]

    def test_a_running_chat_offers_pause(self) -> None:
        markup = kb.chat_card_kb(chat_view(), 2)
        assert self.actions(markup) == ["pause", "recheck", "tags", "local", "delete", "page"]
        assert all(ChatCb.unpack(d or "").page == 2 for _, d in buttons(markup))
        assert rows(markup) == [2, 2, 1, 1]

    def test_a_paused_chat_offers_resume(self) -> None:
        assert self.actions(kb.chat_card_kb(chat_view(paused=True), 0))[0] == "resume"

    def test_the_local_only_button_says_which_way_it_switches(self) -> None:
        assert "Включить" in buttons(kb.chat_card_kb(chat_view(local_only=False), 0))[3][0]
        assert "Снять" in buttons(kb.chat_card_kb(chat_view(local_only=True), 0))[3][0]


class TestOtherKeyboards:
    def test_confirm_has_yes_and_no_for_one_token(self) -> None:
        markup = kb.confirm_kb("tok123")
        assert buttons(markup) == [
            (texts.CONFIRM_YES, ConfirmCb(token="tok123", yes=True).pack()),
            (texts.CONFIRM_NO, ConfirmCb(token="tok123", yes=False).pack()),
        ]
        yes = ConfirmCb.unpack(buttons(markup)[0][1] or "")
        assert yes.yes is True
        assert yes.token == "tok123"

    def test_pager(self) -> None:
        assert kb.pager_kb("t", 0, 1) is None
        first = buttons(kb.pager_kb("t", 0, 3))
        assert [b[0] for b in first] == ["1/3", "Вперёд ▶"]
        middle = buttons(kb.pager_kb("t", 1, 3))
        assert [b[0] for b in middle] == ["◀ Назад", "2/3", "Вперёд ▶"]
        assert PageCb.unpack(middle[0][1] or "").page == 0
        assert PageCb.unpack(middle[2][1] or "").page == 2
        last = buttons(kb.pager_kb("t", 2, 3))
        assert [b[0] for b in last] == ["◀ Назад", "3/3"]

    def test_jobs(self) -> None:
        job = JobView.model_validate(
            {
                "name": "digest_weekly",
                "cron": "c",
                "timezone": "UTC",
                "enabled": True,
                "misfire": "skip",
            }
        )
        markup = kb.jobs_kb([job, job.model_copy(update={"name": "backup"})])
        assert [JobCb.unpack(d or "").name for _, d in buttons(markup)] == [
            "digest_weekly",
            "backup",
        ]

    def test_settings_buttons(self) -> None:
        manual = buttons(kb.settings_kb(settings_view(DigestMode.MANUAL)))
        auto = buttons(kb.settings_kb(settings_view(DigestMode.AUTO)))
        assert manual[0][0] == "Режим → auto"
        assert auto[0][0] == "Режим → manual"
        assert [SettingsCb.unpack(d or "").action for _, d in manual] == [
            "mode",
            "hours_down",
            "hours_up",
            "thr_down",
            "thr_up",
            "target",
        ]

    def test_digest_list_toggle_names_the_other_mode(self) -> None:
        views_ = [digest_view(status="draft"), digest_view(status="published", digest_id=13)]
        manual = buttons(kb.digests_list_kb(views_, DigestMode.MANUAL))
        assert manual[0] == ("№12 · черновик", DigestCb(action="open", id=12).pack())
        assert manual[1][0] == "№13 · опубликован"
        assert manual[-1][0] == "Переключить на auto"
        assert buttons(kb.digests_list_kb([], DigestMode.AUTO))[-1][0] == "Переключить на manual"

    def test_is_draft(self) -> None:
        assert kb.is_draft(digest_view(status="draft"))
        assert not kb.is_draft(digest_view(status="approved"))


class TestDigestKeyboard:
    def test_the_five_actions_remove_buttons_and_thumbs(self) -> None:
        markup = kb.digest_kb(digest_view(items=[item(1), item(2), item(3)]))
        pairs = [
            (DigestCb.unpack(d or "").action, DigestCb.unpack(d or "").n)
            for _, d in buttons(markup)
        ]
        assert pairs[:4] == [("publish", 0), ("rewrite", 0), ("edit", 0), ("reject", 0)]
        assert [p for p in pairs if p[0] == "rm"] == [("rm", 1), ("rm", 2), ("rm", 3)]
        assert [p for p in pairs if p[0] == "up"] == [("up", 1), ("up", 2), ("up", 3)]
        assert [p for p in pairs if p[0] == "down"] == [("down", 1), ("down", 2), ("down", 3)]
        labels = [b[0] for b in buttons(markup)]
        assert texts.DIGEST_BTN_PUBLISH in labels
        assert "Убрать пункт 2" in labels
        assert "№3 👍" in labels
        assert "№3 👎" in labels

    def test_removed_items_have_no_buttons(self) -> None:
        markup = kb.digest_kb(digest_view(items=[item(1), item(2, removed=True)]))
        numbers = {DigestCb.unpack(d or "").n for _, d in buttons(markup)} - {0}
        assert numbers == {1}

    def test_no_items_leaves_only_the_actions(self) -> None:
        assert len(buttons(kb.digest_kb(digest_view(items=[])))) == 4

    def test_the_whole_keyboard_stays_inside_telegrams_limit(self) -> None:
        markup = kb.digest_kb(digest_view(items=[item(i) for i in range(1, 11)]))
        assert len(buttons(markup)) <= 100


class TestCallbackData:
    def test_every_callback_fits_in_64_bytes(self) -> None:
        long_chat = chat_view(chat_id=None, reference="r" * 200, name="n" * 200)
        markups = [
            kb.chats_list_kb([long_chat] * 9, 0),
            kb.chat_card_kb(long_chat, 99),
            kb.confirm_kb("a" * 12),
            kb.pager_kb("b" * 8, 3, 5),
            kb.digest_kb(digest_view(digest_id=10**9, items=[item(99)])),
            kb.settings_kb(settings_view()),
        ]
        for markup in markups:
            for _, data in buttons(markup):
                assert data is not None, data
                assert len(data.encode()) <= 64, data
        assert len(AskCb(token="x" * 8).pack().encode()) <= 64
        assert len(InterestCb(action="topic", idx=99).pack().encode()) <= 64

    def test_prefixes_do_not_collide(self) -> None:
        prefixes = [
            c.__prefix__
            for c in (ChatCb, DigestCb, ConfirmCb, PageCb, JobCb, AskCb, SettingsCb, InterestCb)
        ]
        assert len(prefixes) == len(set(prefixes))


class TestAnswerKeyboards:
    def test_every_answer_gets_the_two_thumbs_with_its_id(self) -> None:
        markup = kb.answer_kb(41)
        assert [[(b.text, b.callback_data) for b in row] for row in markup.inline_keyboard] == [
            [("👍", "rt:up:41"), ("👎", "rt:down:41")]
        ]

    def test_a_cached_answer_also_offers_a_fresh_one(self) -> None:
        markup = kb.answer_kb(41, "tok")
        assert markup.inline_keyboard[1][0].callback_data == "aq:tok"
        assert len(markup.inline_keyboard) == 2

    def test_the_thumbs_fit_the_callback_data_limit_for_any_id(self) -> None:
        for answer_id in (1, 2**31, 2**63 - 1):
            for button in kb.rating_row(answer_id):
                assert button.callback_data is not None
                assert len(button.callback_data.encode()) <= 64

    def test_the_rated_thumb_is_marked_and_the_other_rows_stay(self) -> None:
        markup = kb.with_rating(kb.answer_kb(41, "tok"), 41, Rating.DOWN)
        assert [b.text for b in markup.inline_keyboard[0]] == ["👍", "👎 ✓"]
        assert markup.inline_keyboard[1][0].callback_data == "aq:tok"
        cleared = kb.with_rating(markup, 41, None)
        assert [b.text for b in cleared.inline_keyboard[0]] == ["👍", "👎"]
        assert len(cleared.inline_keyboard) == 2

    def test_a_message_without_thumbs_gets_them_on_top(self) -> None:
        plain = InlineKeyboardMarkup(
            inline_keyboard=[[InlineKeyboardButton(text="x", callback_data="x")]]
        )
        markup = kb.with_rating(plain, 7, Rating.UP)
        assert [b.callback_data for b in markup.inline_keyboard[0]] == ["rt:up:7", "rt:down:7"]
        assert markup.inline_keyboard[1][0].callback_data == "x"
        assert kb.with_rating(None, 7, None).inline_keyboard[0][0].callback_data == "rt:up:7"
