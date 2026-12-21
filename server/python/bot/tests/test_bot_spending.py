from datetime import UTC, datetime
from typing import Any
from zoneinfo import ZoneInfo

from bot_helpers import FakeBot, make_message

from homedeck_bot import report_views, spending_views, texts
from homedeck_bot.handlers import status
from homedeck_common.api import (
    AliasSpending,
    ChainFigure,
    ChainState,
    Finding,
    ModelUse,
    MorningReport,
    SpendingReport,
    SpendingStatus,
    SpendingWeek,
    Verdict,
    WeeklyReport,
)

NOW = datetime(2026, 12, 21, 7, 0, tzinfo=UTC)
TZ = ZoneInfo("UTC")


def alias(
    name: str = "smart",
    status: SpendingStatus = SpendingStatus.WARNING,
    limit: int | None = 1000,
    used: tuple[int, int] = (700, 150),
    **extra: Any,
) -> AliasSpending:
    percent = None if limit is None else (used[0] + used[1]) * 100 / limit
    return AliasSpending(
        alias=name,
        paid=limit is not None,
        limit=limit,
        tokens_in=used[0],
        tokens_out=used[1],
        calls=9,
        percent=percent,
        status=status,
        **extra,
    )


def report(
    aliases: list[AliasSpending] | None = None, chains: list[ChainFigure] | None = None
) -> SpendingReport:
    return SpendingReport(
        at=NOW,
        day="2026-12-21",
        zone="UTC",
        warn_percent=80,
        aliases=aliases if aliases is not None else [],
        chains=chains or [],
    )


def test_a_quiet_day_says_nobody_called_a_model() -> None:
    text = spending_views.spending(report())
    assert "2026-12-21 (UTC)" in text
    assert texts.SPENDING_EMPTY in text
    assert texts.SPENDING_WARN_AT.format(percent=80) in text


def test_a_paid_alias_is_shown_against_its_limit_with_its_status_and_models() -> None:
    line = alias(refused=3, estimated_calls=2, estimated_tokens=40)
    line.models.append(ModelUse(model="gemini-test", calls=9, tokens=850))
    line.models.append(ModelUse(model="", calls=1, tokens=5))
    text = spending_views.spending(report([line]))
    assert "<b>smart</b>: 850 из 1000 (85%)" in text
    assert texts.SPENDING_STATUS_WORDS["warning"] in text
    assert "отказов 3" in text
    assert "оценка" in text
    assert "2 отв., 40 ток." in text
    assert "gemini-test: 9 обращ., 850 ток." in text
    assert texts.SPENDING_MODEL_UNNAMED in text


def test_a_free_alias_has_no_limit_in_its_line() -> None:
    free = alias("small", SpendingStatus.FREE, None, (10, 5))
    text = spending_views.spending(report([free]))
    assert "<b>small</b>: 15 ток." in text
    assert "из" not in text.split("<b>small</b>")[1].split("\n")[0]


def test_every_status_and_chain_state_has_a_sentence() -> None:
    assert set(texts.SPENDING_STATUS_WORDS) == {status.value for status in SpendingStatus}
    assert set(texts.SPENDING_CHAIN_WORDS) == {state.value for state in ChainState}


def test_the_chains_are_listed_with_their_counts() -> None:
    chain = ChainFigure(alias="small", state=ChainState.EXHAUSTED, clean=4, degraded=1, exhausted=2)
    text = spending_views.spending(report([alias()], [chain]))
    assert texts.SPENDING_CHAINS in text
    assert "small: бесплатные модели исчерпаны (обычных 4, слабых 1, без ответа 2)" in text


def test_what_a_name_carries_is_escaped() -> None:
    text = spending_views.spending(report([alias("<b>x</b>")]))
    assert "&lt;b&gt;x&lt;/b&gt;" in text
    assert "<b>x</b>" not in text


def morning(spending: SpendingReport | None, reasons: list[Finding] | None = None) -> MorningReport:
    return MorningReport(
        at=NOW,
        verdict=Verdict.LOOK if reasons else Verdict.FINE,
        reasons=reasons or [],
        spending=spending,
    )


def test_the_morning_report_has_a_spending_block_only_when_something_is_to_show() -> None:
    assert texts.REPORT_HEAD_SPENDING not in report_views.morning(morning(None), TZ)
    assert texts.REPORT_HEAD_SPENDING not in report_views.morning(morning(report()), TZ)
    text = report_views.morning(morning(report([alias()])), TZ)
    assert texts.REPORT_HEAD_SPENDING in text
    assert "smart: 850 из 1000 (85%)" in text


def test_the_new_reason_codes_have_their_own_sentences() -> None:
    reasons = [
        Finding(code="spending_warn", subject="smart", value=85.0),
        Finding(code="spending_limit", subject="smart", value=100.0),
        Finding(code="models_exhausted", subject="small"),
    ]
    text = report_views.morning(morning(report(), reasons), TZ)
    assert "подходит к дневному лимиту: 85%" in text
    assert "Дневной лимит токенов модели smart исчерпан (100%)" in text
    assert "Бесплатные модели small исчерпаны" in text
    assert "❔" not in text


def weekly(spending: list[SpendingWeek], observations: list[Finding] | None = None) -> WeeklyReport:
    return WeeklyReport(
        at=NOW,
        week_from=NOW,
        week_to=NOW,
        history_days=30,
        enough_history=True,
        spending=spending,
        observations=observations or [],
    )


def test_the_weekly_report_shows_days_at_the_limit_and_names_a_limit_hit_often() -> None:
    week = SpendingWeek(
        alias="smart", tokens=5000, days_warned=1, days_at_limit=3, refused=4, degraded=5
    )
    finding = Finding(code="limit_hit_often", subject="smart", value=3.0)
    text = "\n".join(report_views.weekly(weekly([week], [finding]), TZ))
    assert texts.REPORT_WEEK_SPENDING in text
    assert "smart: 5000 ток., у лимита дней 3, близко дней 1, отказов 4, слабых ответов 5" in text
    assert "исчерпан в 3 днях недели" in text


def test_a_week_without_spending_has_no_such_block() -> None:
    assert texts.REPORT_WEEK_SPENDING not in "\n".join(report_views.weekly(weekly([]), TZ))


class TestSpendingCommand:
    async def test_the_command_reads_the_report_and_shows_it(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.spending.return_value = report([alias()])
        await status.spending(make_message(bot), ctx)
        control.spending.assert_awaited_once_with()
        assert "<b>smart</b>" in bot.texts[0]
