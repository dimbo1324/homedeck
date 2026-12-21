from zoneinfo import ZoneInfo

import pytest
from bot_helpers import (
    NOW_TEXT,
    ask_response,
    chat_view,
    digest_view,
    item,
    settings_view,
    status_report,
)

from homedeck_bot import texts, views
from homedeck_bot.fmt import is_balanced
from homedeck_common.api import (
    HotItem,
    InterestsView,
    JobView,
    MediaQueues,
    SearchHit,
    UsageReport,
)
from homedeck_common.events import Alert, AlertLevel
from homedeck_common.settings import DigestMode

TZ = ZoneInfo("UTC")


class TestStatus:
    def test_sections_and_escaping(self) -> None:
        text = views.status(status_report(), TZ)
        assert is_balanced(text)
        assert texts.STATUS_TITLE in text
        assert "Время работы: 1 ч 1 мин" in text
        assert "🟢 bot" in text
        assert "🔴 linker — нет сигнала" in text
        assert "<b>Сборщик:</b> running" in text
        assert "catch_up, последний id 99, 50%" in text
        assert "no access &lt;x&gt;" in text
        assert "w &amp; w" in text
        assert "FloodWait 30 с" in text
        assert "enricher-msg (MSG): ждут 3, в работе 1, повторов 2" in text
        assert "idle" not in text
        assert "свободно 400 Б из 1000 Б (занято 60%)" in text
        assert "<b>GPU:</b> transcriber; окно 01:00-07:00, сейчас ночное окно" in text
        assert "Упавших задач за сутки: 2" in text
        assert "20.12.2026 15:04:05 UTC" in text

    def test_no_collector_and_quiet_queues(self) -> None:
        report = status_report().model_copy(
            update={
                "collector": None,
                "queues": [],
                "disk": None,
                "failed_jobs_24h": 0,
                "last_wake": None,
            }
        )
        text = views.status(report, TZ)
        assert texts.STATUS_NO_COLLECTOR in text
        assert "<b>Очереди</b>: пусто" in text
        assert "Диск" not in text
        assert "Упавших" not in text
        assert "пробуждение" not in text

    def test_the_last_wake_is_reported_with_its_downtime(self) -> None:
        assert "Последнее пробуждение: 20.12.2026 15:04:05 UTC, простой 1 мин" in views.status(
            status_report(), TZ
        )


class TestChats:
    def test_card(self) -> None:
        card = views.chat_card(chat_view(title="A <b> chat"), TZ)
        assert "<b>A &lt;b&gt; chat</b>" in card
        assert "@example_chat" in card
        assert "supergroup" in card
        assert "Состояние: включён, фаза: live" in card
        assert "Сообщений: 10" in card
        assert "Отставание: 3 с" in card
        assert "local_only: нет" in card
        assert "Теги: banks" in card
        assert is_balanced(card)

    def test_card_states(self) -> None:
        assert "на паузе" in views.chat_card(chat_view(paused=True), TZ)
        assert "выключен" in views.chat_card(chat_view(enabled=False), TZ)
        assert "local_only: да" in views.chat_card(chat_view(local_only=True), TZ)
        bare = views.chat_card(
            chat_view(
                title=None,
                name=None,
                username=None,
                chat_id=None,
                tags=[],
                lag_s=None,
                kind=None,
                resolution="pending",
            ),
            TZ,
        )
        assert "<b>@example_chat</b>" in bare
        assert "Теги: —" in bare
        assert "id: —" in bare
        assert "pending" in bare

    def test_overview_counts_active_chats(self) -> None:
        text = views.chats_overview([chat_view(), chat_view(paused=True), chat_view(enabled=False)])
        assert "Всего: 3, собирается: 1" in text


class TestSearch:
    HIT = SearchHit.model_validate(
        {
            "chat_id": 1,
            "chat_title": "T <x>",
            "msg_id": 5,
            "date": NOW_TEXT,
            "snippet": "a «match» <b>",
            "link": "https://t.me/c/5",
            "kind": "voice",
            "copies": 3,
            "copy_chats": 2,
            "score": 1.0,
        }
    )

    def test_a_hit_highlights_matches_and_links(self) -> None:
        text = views.search_hit(7, self.HIT, TZ)
        assert text.startswith(
            "<b>7. T &lt;x&gt;</b> [voice] · 20.12.2026 15:04:05 UTC · копий: 3 в 2 чатах"
        )
        assert "a <b>match</b> &lt;b&gt;" in text
        assert '<a href="https://t.me/c/5">открыть</a>' in text
        assert is_balanced(text)

    def test_a_link_only_members_can_open_says_so(self) -> None:
        private = self.HIT.model_copy(update={"link_public": False})
        public = self.HIT.model_copy(update={"link_public": True})
        assert "только участникам чата" in views.search_hit(1, private, TZ)
        assert "только участникам чата" not in views.search_hit(1, public, TZ)

    def test_a_hit_without_a_link_or_copies(self) -> None:
        plain = self.HIT.model_copy(update={"link": None, "copies": 1, "kind": "text"})
        text = views.search_hit(1, plain, TZ)
        assert "ссылки нет" in text
        assert "копий" not in text
        assert "[text]" not in text

    def test_a_page_has_the_total_and_numbers_continue(self) -> None:
        text = views.search_page([self.HIT, self.HIT], 11, TZ, 42)
        assert text.startswith("<i>Найдено: 42</i>")
        assert "<b>11. " in text
        assert "<b>12. " in text


class TestHot:
    def test_empty(self) -> None:
        assert views.hot([]) == texts.HOT_EMPTY

    def test_items(self) -> None:
        topic = HotItem.model_validate(
            {
                "item_type": "thread",
                "item_id": "1",
                "title": "Fees <up>",
                "score": 3.14159,
                "messages": 20,
                "authors": 7,
                "chats": ["One", "Two", "Three", "Four"],
                "z_trend": 2.5,
                "sample_links": ["https://t.me/a/1", "https://t.me/a/2"],
            }
        )
        text = views.hot([topic])
        assert "<b>1. Fees &lt;up&gt;</b>" in text
        assert "счёт 3.1 · сообщений 20 · авторов 7, тренд z=+2.5" in text
        assert "One, Two, Three" in text
        assert "Four" not in text
        assert text.count("<a href") == 2
        no_trend = topic.model_copy(update={"z_trend": None})
        assert "тренд" not in views.hot([no_trend])


class TestAsk:
    def test_verified_citations_are_links_and_unverified_are_a_warning(self) -> None:
        text = views.ask_answer(ask_response(), TZ)
        assert '<a href="https://t.me/pub/5">[1]</a>' in text
        assert "[2]" in text
        assert '">[2]</a>' not in text
        assert "[9]" in text
        assert '">[9]</a>' not in text
        assert texts.ASK_UNVERIFIED.format(markers="[9]") in text
        assert is_balanced(text)

    def test_the_source_list_links_only_where_a_link_exists(self) -> None:
        text = views.ask_answer(ask_response(), TZ)
        assert texts.ASK_SOURCES in text
        assert '[1] <a href="https://t.me/pub/5">Public chat</a> · 20.12.2026 15:04:05 UTC' in text
        assert "[2] Private chat · 20.12.2026 15:04:05 UTC (ссылки нет)" in text

    def test_footer(self) -> None:
        text = views.ask_answer(ask_response(cached=True), TZ)
        assert "<i>smart, из кэша · вызовов инструментов: 2 · 1.5 с</i>" in text
        assert "из кэша" not in views.ask_answer(ask_response(), TZ)

    def test_no_citations_no_sources_block(self) -> None:
        text = views.ask_answer(
            ask_response(citations=[], unverified_citations=[], answer_md="plain"), TZ
        )
        assert texts.ASK_SOURCES not in text
        assert "⚠️" not in text
        assert text.startswith("plain")

    def test_a_link_the_model_wrote_itself_is_never_clickable(self) -> None:
        response = ask_response(
            answer_md="[click](https://phish.example/x) [1]", unverified_citations=[]
        )
        text = views.ask_answer(response, TZ)
        assert "phish.example/x" not in text
        assert "click (phish.example)" in text

    def test_markup_in_a_title_cannot_break_the_message(self) -> None:
        response = ask_response(
            citations=[
                {
                    "n": 1,
                    "chat_id": 1,
                    "msg_id": 1,
                    "chat_title": "<i>x",
                    "date": NOW_TEXT,
                    "link": "https://t.me/a/1",
                    "snippet": "",
                }
            ]
        )
        assert is_balanced(views.ask_answer(response, TZ))


class TestDigests:
    def test_card(self) -> None:
        view = digest_view(
            publish_at=NOW_TEXT,
            telegraph_url="https://telegra.ph/x",
            items=[item(1), item(2, removed=True)],
        )
        text = views.digest_card(view, TZ)
        assert "<b>Дайджест №12</b> — черновик" in text
        assert "Канал: @digest_channel" in text
        assert "Пунктов: 1" in text
        assert "Публикация: 20.12.2026 15:04:05 UTC" in text
        assert f'<a href="https://telegra.ph/x">{texts.TELEGRAPH_LINK}</a>' in text

    def test_list(self) -> None:
        views_ = [digest_view(status="published"), digest_view(status="draft", digest_id=13)]
        text = views.digests_list(views_, "auto", 6, TZ)
        assert "Режим: <b>auto</b> (публикация через 6 ч)" in text
        assert "№12 · опубликован · @digest_channel" in text
        assert "№13 · черновик" in text
        assert texts.DIGESTS_EMPTY in views.digests_list([], "manual", 6, TZ)
        assert "публикация через" not in views.digests_list([], "manual", 6, TZ)


class TestMisc:
    def test_jobs(self) -> None:
        job = JobView.model_validate(
            {
                "name": "digest_weekly",
                "cron": "0 0 10 * * Sun",
                "timezone": "America/Montevideo",
                "enabled": False,
                "misfire": "run_once",
                "last_run_at": None,
                "next_run_at": NOW_TEXT,
                "last_result": "ok <1>",
            }
        )
        text = views.jobs([job], TZ)
        assert "<b>digest_weekly</b> (выключена)" in text
        assert "прошлый: —" in text
        assert "ok &lt;1&gt;" in text
        assert views.jobs([], TZ) == texts.JOBS_EMPTY

    def test_media(self) -> None:
        queues = MediaQueues.model_validate(
            {
                "queues": [
                    {
                        "stream": "MEDIA",
                        "consumer": "transcriber",
                        "pending": 4,
                        "ack_pending": 0,
                        "redelivered": 0,
                    }
                ],
                "by_status": [
                    {"kind": "voice", "status": "done", "count": 3},
                    {"kind": "voice", "status": "failed", "count": 1},
                ],
                "links_by_status": [{"kind": "link", "status": "ok", "count": 2}],
                "recent_errors": [
                    {"at": NOW_TEXT, "stage": "ocr", "key": "k" * 50, "error": "bad <e>"}
                ],
            }
        )
        text = views.media(queues, TZ)
        assert "transcriber (MEDIA): ждут 4" in text
        assert "voice — готово: 3, ошибка: 1" in text
        assert "link — готово: 2" in text
        assert "ocr" in text
        assert "bad &lt;e&gt;" in text
        assert is_balanced(text)

    def test_media_without_data(self) -> None:
        text = views.media(MediaQueues(), TZ)
        assert "пусто" in text
        assert "Последние ошибки" not in text

    def test_usage(self) -> None:
        day = UsageReport.model_validate(
            {
                "from": NOW_TEXT,
                "to": NOW_TEXT,
                "rows": [
                    {
                        "provider": "gemini",
                        "model_group": "smart",
                        "requests": 3,
                        "prompt_tokens": 10,
                        "completion_tokens": 5,
                        "failures": 1,
                    }
                ],
            }
        )
        week = UsageReport.model_validate({"from": NOW_TEXT, "to": NOW_TEXT, "rows": []})
        text = views.usage(day, week)
        assert "gemini / smart: 3 запр., 10+5 ток., ошибок 1" in text
        assert texts.USAGE_EMPTY in text

    def test_interests(self) -> None:
        view = InterestsView.model_validate(
            {
                "threshold": 0.45,
                "topics": [
                    {
                        "name": "banks",
                        "description": "d" * 300,
                        "positive": ["a"],
                        "negative": ["b", "c"],
                        "learned_positive": 4,
                        "learned_negative": 5,
                    }
                ],
            }
        )
        text = views.interests(view)
        assert "Порог релевантности: 0.45" in text
        assert "+1 / −2" in text
        assert "+4 / −5" in text
        assert "…" in text
        assert views.interests(InterestsView(threshold=0.5, topics=[])) == texts.INTERESTS_EMPTY

    def test_settings(self) -> None:
        text = views.settings(settings_view(DigestMode.AUTO, 8, 0.5), TZ)
        assert "Режим дайджестов: <b>auto</b>" in text
        assert "через: 8 ч" in text
        assert "Порог релевантности: 0.50" in text
        assert "Канал по умолчанию: @digest_channel" in text

    def test_alert(self) -> None:
        alert = Alert(
            level=AlertLevel.CRITICAL, code="disk_high", service="collector", message="disk <full>"
        )
        assert views.alert(alert, 0) == "🚨 <b>collector</b> · disk_high\ndisk &lt;full&gt;"
        assert views.alert(alert, 3).endswith("(повторялось ещё 3 р.)")

    def test_deleted_history_is_said_in_russian_with_how_much_went(self) -> None:
        said = "so the oldest collected history was deleted: freed 12 GB: deleted 5 parts"
        alert = Alert(
            level=AlertLevel.WARNING, code="disk_freed", service="collector", message=said
        )
        text = views.alert(alert, 0)
        assert "файлы: 5, освобождено 12 ГБ" in text
        assert is_balanced(text)
        reworded = alert.model_copy(update={"message": "other words"})
        assert "other words" in views.alert(reworded, 0)

    @pytest.mark.parametrize(
        ("level", "emoji"), [(AlertLevel.INFO, "ℹ️"), (AlertLevel.WARNING, "⚠️")]
    )
    def test_alert_levels(self, level: AlertLevel, emoji: str) -> None:
        alert = Alert(level=level, code="c", service="s", message="m")
        assert views.alert(alert, 0).startswith(emoji)


def test_waiting_media_say_what_they_wait_for() -> None:
    queues = MediaQueues.model_validate(
        {
            "by_status": [
                {"kind": "voice", "status": "deferred", "count": 3, "reason": "night_window"},
                {"kind": "voice", "status": "deferred", "count": 2, "reason": "part_offline"},
                {"kind": "voice", "status": "brand_new", "count": 1},
            ]
        }
    )
    text = views.media(queues, TZ)
    assert "voice — ждут ночного окна: 3, ждут отключённый диск: 2, brand_new: 1" in text


def test_a_digest_shows_its_heading_once_it_has_one() -> None:
    named = digest_view().model_copy(update={"title": "Неделя <о визах>"})
    assert "«Неделя &lt;о визах&gt;»" in views.digest_card(named, TZ)
    assert "«Неделя &lt;о визах&gt;»" in views.digests_list([named], "manual", 0, TZ)
    unnamed = digest_view().model_copy(update={"title": None})
    assert "«" not in views.digest_card(unnamed, TZ)
