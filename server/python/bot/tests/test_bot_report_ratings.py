from datetime import UTC, datetime
from zoneinfo import ZoneInfo

from homedeck_bot import report_views, texts
from homedeck_common.api import Finding, RatingGroup, RatingsWeek, WeeklyReport

NOW = datetime(2026, 12, 20, 15, 4, 5, tzinfo=UTC)
TZ = ZoneInfo("UTC")


def weekly(ratings: RatingsWeek, observations: list[Finding] | None = None) -> WeeklyReport:
    return WeeklyReport(
        at=NOW,
        week_from=NOW,
        week_to=NOW,
        history_days=30,
        enough_history=True,
        ratings=ratings,
        observations=observations or [],
    )


def test_a_week_without_ratings_has_no_ratings_block() -> None:
    text = "\n".join(report_views.weekly(weekly(RatingsWeek()), TZ))
    assert texts.REPORT_WEEK_RATINGS not in text


def test_the_ratings_block_shows_share_week_before_and_groups_without_any_text() -> None:
    ratings = RatingsWeek(
        up=6,
        down=2,
        good_percent=75.0,
        previous_up=4,
        previous_down=4,
        previous_good_percent=50.0,
        answers=20,
        groups=[
            RatingGroup(alias="smart", cached=False, up=5, down=2, good_percent=71.4),
            RatingGroup(alias="none", cached=True, up=1, down=0, good_percent=100.0),
        ],
    )
    text = "\n".join(report_views.weekly(weekly(ratings), TZ))
    assert texts.REPORT_WEEK_RATINGS in text
    assert "👍 6 · 👎 2 · хороших 75% (неделей раньше: 50%) · ответов 20" in text
    assert "smart: 👍 5 · 👎 2" in text
    assert "none (из кэша): 👍 1 · 👎 0" in text


def test_the_worse_rating_observation_has_its_own_sentence() -> None:
    finding = Finding(code="answers_rated_worse", value=40.0)
    text = "\n".join(report_views.weekly(weekly(RatingsWeek(), [finding]), TZ))
    assert "упала на 40 п.п." in text
