from datetime import UTC, datetime
from typing import Any
from zoneinfo import ZoneInfo

import pytest

from homedeck_bot import report_views, texts
from homedeck_common.api import Finding, MorningReport, WeeklyReport

AT = datetime(2026, 12, 21, 6, 0, 0, tzinfo=UTC)
TZ = ZoneInfo("UTC")
WHEN = "21.12.2026 06:00:00 UTC"


def morning(**changes: Any) -> MorningReport:
    data: dict[str, Any] = {"at": AT, "verdict": "fine"}
    data.update(changes)
    return MorningReport.model_validate(data)


def weekly(**changes: Any) -> WeeklyReport:
    data: dict[str, Any] = {
        "at": AT,
        "week_from": AT,
        "week_to": AT,
        "history_days": 12,
        "enough_history": True,
    }
    data.update(changes)
    return WeeklyReport.model_validate(data)


class TestFinding:
    def test_a_known_code_is_a_sentence_with_its_figures(self) -> None:
        item = Finding(code="disk_low", subject="/data", value=7.5)
        assert report_views.finding(item, texts.REPORT_REASONS) == (
            "На диске /data осталось мало места: 7.5% свободно."
        )

    def test_a_whole_number_has_no_fraction(self) -> None:
        item = Finding(code="disk_critical", subject="/data", value=3.0)
        assert "3% свободно" in report_views.finding(item, texts.REPORT_REASONS)

    def test_a_missing_subject_and_value_are_dashes(self) -> None:
        item = Finding(code="disk_low")
        assert report_views.finding(item, texts.REPORT_REASONS) == (
            "На диске — осталось мало места: —% свободно."
        )

    def test_a_code_nobody_knows_is_shown_as_it_is_and_escaped(self) -> None:
        item = Finding(code="new<code>", subject="a&b", value=2.0)
        text = report_views.finding(item, texts.REPORT_REASONS)
        assert text == "❔ new&lt;code&gt; a&amp;b 2"

    def test_a_subject_is_escaped_in_a_known_sentence(self) -> None:
        item = Finding(code="service_down", subject="<bot>")
        assert "&lt;bot&gt;" in report_views.finding(item, texts.REPORT_REASONS)

    @pytest.mark.parametrize("code", sorted(texts.REPORT_REASONS))
    def test_every_reason_sentence_formats_with_only_a_subject_and_a_value(self, code: str) -> None:
        text = report_views.finding(
            Finding(code=code, subject="x", value=1.0), texts.REPORT_REASONS
        )
        assert not text.startswith("❔")

    @pytest.mark.parametrize("code", sorted(texts.REPORT_OBSERVATIONS))
    def test_every_observation_sentence_formats_too(self, code: str) -> None:
        text = report_views.finding(
            Finding(code=code, subject="x", value=1.0), texts.REPORT_OBSERVATIONS
        )
        assert not text.startswith("❔")


class TestMorning:
    def test_a_quiet_system_says_fine_and_has_no_empty_lists(self) -> None:
        text = report_views.morning(morning(), TZ)
        assert texts.REPORT_MORNING_TITLE.format(when=WHEN) in text
        assert texts.REPORT_VERDICT_FINE in text
        assert texts.REPORT_VERDICT_LOOK not in text
        assert texts.REPORT_BACKUP_NONE in text
        assert texts.REPORT_RESTORE_NONE in text
        assert texts.REPORT_FAILURES_NONE in text
        for head in (
            texts.REPORT_HEAD_SERVICES,
            texts.REPORT_HEAD_DISKS,
            texts.REPORT_HEAD_QUEUES,
            texts.REPORT_HEAD_MODELS,
            texts.REPORT_HEAD_SPENDING,
            texts.REPORT_HEAD_NEXT,
        ):
            assert head not in text

    def test_the_reasons_are_listed_when_the_verdict_is_look(self) -> None:
        report = morning(
            verdict="look",
            reasons=[
                {"code": "disk_low", "subject": "/data", "value": 7.5},
                {"code": "backup_missing"},
            ],
        )
        text = report_views.morning(report, TZ)
        assert texts.REPORT_VERDICT_LOOK in text
        assert "• На диске /data осталось мало места: 7.5% свободно." in text
        assert f"• {texts.REPORT_REASONS['backup_missing']}" in text

    def test_services_volumes_queues_and_next_jobs_are_shown(self) -> None:
        report = morning(
            services=[
                {"service": "collector", "state": "up"},
                {"service": "bot", "state": "down"},
                {"service": "agent", "state": "strange"},
            ],
            volumes=[
                {
                    "volume": "/data",
                    "roles": ["archive"],
                    "total_bytes": 100 * 1024**3,
                    "free_bytes": 8 * 1024**3,
                    "free_percent": 8.0,
                }
            ],
            queues=[
                {
                    "stream": "MSG",
                    "consumer": "indexer",
                    "pending": 40,
                    "ack_pending": 0,
                    "redelivered": 0,
                }
            ],
            next_jobs=[{"name": f"job{n}", "at": AT} for n in range(5)],
        )
        text = report_views.morning(report, TZ)
        assert "🟢 collector · 🔴 bot · ⚪ agent" in text
        assert "• /data: свободно 8.0 ГБ (8%)" in text
        assert "• MSG/indexer: 40" in text
        assert f"job0 — {WHEN}" in text
        assert "job2" in text
        assert "job3" not in text

    def test_a_backup_and_a_restore_check_are_told_with_their_moments(self) -> None:
        report = morning(
            backup={"last_at": AT, "last_bytes": 2048, "last_result": "ok", "kept": 3},
            restore_check={"last_at": AT, "ok": False},
        )
        text = report_views.morning(report, TZ)
        assert (
            texts.REPORT_BACKUP_LINE.format(when=WHEN, size="2.0 КБ", result="успешно", kept=3)
            in text
        )
        assert texts.REPORT_RESTORE_FAILED.format(when=WHEN) in text

    def test_a_restore_check_that_passed_and_an_unknown_result_word(self) -> None:
        report = morning(
            backup={"last_at": AT, "last_bytes": None, "last_result": "weird<", "kept": 0},
            restore_check={"last_at": AT, "ok": True},
        )
        text = report_views.morning(report, TZ)
        assert texts.REPORT_RESTORE_OK.format(when=WHEN) in text
        assert "weird&lt;" in text

    def test_failures_are_capped_at_five_of_each_kind(self) -> None:
        report = morning(
            failures={
                "failed_jobs": 2,
                "alerts": [{"name": f"alert{n}", "count": 9 - n} for n in range(8)],
                "processes": [{"name": f"proc{n}", "count": 1} for n in range(8)],
            }
        )
        text = report_views.morning(report, TZ)
        assert texts.REPORT_FAILED_JOBS.format(count=2) in text
        assert "alert4: 5" in text
        assert "alert5" not in text
        assert "proc4: 1" in text
        assert "proc5" not in text
        assert texts.REPORT_FAILURES_NONE not in text

    def test_the_models_are_listed_or_the_unreadable_log_is_said(self) -> None:
        row = {
            "provider": "p",
            "model_group": "smart",
            "requests": 3,
            "prompt_tokens": 100,
            "completion_tokens": 50,
            "failures": 1,
        }
        known = report_views.morning(morning(models=[row]), TZ)
        assert "• smart: 3 обращ., 150 ток., ошибок 1" in known
        unknown = report_views.morning(morning(models_known=False), TZ)
        assert texts.REPORT_MODELS_UNKNOWN in unknown

    def test_the_collected_line_carries_both_numbers(self) -> None:
        text = report_views.morning(morning(collected={"messages": 12, "chats": 2}), TZ)
        assert texts.REPORT_COLLECTED.format(messages=12, chats=2) in text

    def test_the_time_is_shown_in_the_owners_zone_with_seconds(self) -> None:
        text = report_views.morning(morning(), ZoneInfo("Asia/Tashkent"))
        assert "21.12.2026 11:00:00 +05" in text


class TestWeekly:
    def test_an_empty_week_has_one_part_that_says_nothing_notable(self) -> None:
        parts = report_views.weekly(weekly(), TZ)
        assert len(parts) == 1
        assert texts.REPORT_HISTORY.format(days=12) in parts[0]
        assert texts.REPORT_WEEK_NOTHING in parts[0]
        assert texts.REPORT_WEEK_LOOK not in parts[0]

    def test_the_observations_are_the_things_to_look_at(self) -> None:
        parts = report_views.weekly(
            weekly(observations=[{"code": "disk_full_soon", "subject": "/data", "value": 9.0}]),
            TZ,
        )
        assert texts.REPORT_WEEK_LOOK in parts[0]
        assert "• Диск /data заполнится примерно через 9 дн." in parts[0]
        assert texts.REPORT_WEEK_NOTHING not in parts[0]

    def test_speeds_failures_and_their_heads_come_in_the_first_part(self) -> None:
        speed = {
            "process": "tools.call",
            "label": "",
            "runs": 40,
            "p50_ms": 120,
            "p95_ms": 90_000,
        }
        slower = dict(speed, process="llm.chat", label="smart", previous_p95_ms=30_000)
        failure = {
            "process": "tools.call",
            "error": "timeout",
            "count": 4,
            "runs": 40,
            "percent": 10.0,
        }
        first = report_views.weekly(
            weekly(
                slowest=[speed],
                slower=[slower],
                failures=[failure],
                new_failures=[dict(failure, error="boom<")],
            ),
            TZ,
        )[0]
        assert texts.REPORT_WEEK_SLOWEST in first
        assert "tools.call: 40 запусков" in first
        assert texts.REPORT_WEEK_SLOWER in first
        assert "smart: 40 запусков" in first
        assert texts.REPORT_SPEED_WAS.format(was="30 с") in first
        assert "tools.call timeout: 4 из 40 (10%)" in first
        assert texts.REPORT_WEEK_NEW_FAILURES in first
        assert "boom&lt;" in first

    def test_the_rankings_name_the_most_used_never_used_and_silent(self) -> None:
        parts = report_views.weekly(
            weekly(
                tools={
                    "most": [{"name": "search_messages", "count": 12}],
                    "never": ["a", "b"],
                    "idle": ["old"],
                },
                commands={"most": [], "never": [], "idle": []},
            ),
            TZ,
        )
        assert len(parts) == 2
        second = parts[1]
        assert texts.REPORT_WEEK_USED in second
        assert "search_messages 12" in second
        assert texts.REPORT_WEEK_NEVER.format(names="a, b") in second
        assert texts.REPORT_WEEK_IDLE.format(names="old") in second
        assert texts.REPORT_WEEK_COMMANDS not in second

    def test_models_are_in_the_second_part(self) -> None:
        parts = report_views.weekly(
            weekly(
                models=[
                    {
                        "alias": "smart",
                        "calls": 10,
                        "failed": 2,
                        "fallbacks": 1,
                        "tokens_in": 200,
                        "tokens_out": 100,
                        "p50_ms": 1,
                        "p95_ms": 2,
                    }
                ]
            ),
            TZ,
        )
        assert "smart: 10 обращ., ошибок 2, запасная модель 1, токенов 300" in parts[1]

    def test_growth_and_the_forecast_are_a_third_part(self) -> None:
        parts = report_views.weekly(
            weekly(
                growth=[
                    {"subject": "database", "current": 2048, "change_percent": 12.5},
                    {"subject": "messages_per_week", "current": 500},
                    {"subject": "something_else", "current": 7},
                ],
                disk_forecasts=[
                    {
                        "volume": "/data",
                        "free_bytes": 5 * 1024**3,
                        "lost_per_day": 1024**3,
                        "days_left": 5,
                    },
                    {"volume": "/backups", "free_bytes": 1024, "lost_per_day": -50},
                ],
            ),
            TZ,
        )
        assert len(parts) == 2
        third = parts[-1]
        assert texts.REPORT_WEEK_GROWTH in third
        assert "База: 2.0 КБ (12.5%)" in third
        assert "Сообщений за неделю: 500" in third
        assert "something_else: 7" in third
        assert "/data: свободно 5.0 ГБ, убывает 1.0 ГБ в день, хватит примерно на 5 дн." in third
        assert "/backups: свободно 1.0 КБ, убывает 0 Б в день, не убывает" in third
