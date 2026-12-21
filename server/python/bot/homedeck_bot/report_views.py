"""The morning and the weekly report as Telegram HTML. A finding is a fixed code with figures; the
sentence for it lives in `texts`, and a code nobody here knows is shown as it is. Nothing in a
report names a chat or a person, and none of that is added here."""

from collections.abc import Mapping, Sequence
from zoneinfo import ZoneInfo

from homedeck_bot import texts
from homedeck_bot.fmt import esc, fmt_bytes, fmt_dt, fmt_duration
from homedeck_bot.spending_views import morning_lines, week_lines
from homedeck_common.api import (
    Finding,
    GrowthLine,
    MorningReport,
    ProcessSpeed,
    RatingsWeek,
    UsageRanking,
    Verdict,
    WeeklyReport,
)

MAX_LISTED = 5


def _num(value: float | None) -> str:
    if value is None:
        return "—"
    return str(int(value)) if value == int(value) else f"{value:.1f}"


def finding(item: Finding, table: Mapping[str, str]) -> str:
    template = table.get(item.code)
    if template is None:
        extra = ""
        if item.subject is not None:
            extra += f" {esc(item.subject)}"
        if item.value is not None:
            extra += f" {_num(item.value)}"
        return texts.REPORT_UNKNOWN_FINDING.format(code=esc(item.code), details=extra)
    return template.format(
        subject=esc(item.subject) if item.subject is not None else "—", value=_num(item.value)
    )


def _bullets(lines: Sequence[str]) -> str:
    return "\n".join(f"• {line}" for line in lines)


def morning(report: MorningReport, tz: ZoneInfo) -> str:
    blocks = [texts.REPORT_MORNING_TITLE.format(when=fmt_dt(report.at, tz))]
    if report.verdict == Verdict.FINE:
        blocks.append(texts.REPORT_VERDICT_FINE)
    else:
        reasons = [finding(item, texts.REPORT_REASONS) for item in report.reasons]
        blocks.append(f"{texts.REPORT_VERDICT_LOOK}\n{_bullets(reasons)}")
    services = [
        f"{texts.SERVICE_STATES.get(item.state, '⚪')} {esc(item.service)}"
        for item in report.services
    ]
    if services:
        blocks.append(f"{texts.REPORT_HEAD_SERVICES}\n{' · '.join(services)}")
    volumes = [
        f"{esc(item.volume)}: свободно {fmt_bytes(item.free_bytes)} ({_num(item.free_percent)}%)"
        for item in report.volumes
    ]
    if volumes:
        blocks.append(f"{texts.REPORT_HEAD_DISKS}\n{_bullets(volumes)}")
    blocks.append(f"{texts.REPORT_HEAD_BACKUP}\n{_backup_lines(report, tz)}")
    blocks.append(f"{texts.REPORT_HEAD_FAILURES}\n{_failure_lines(report)}")
    queues = [f"{esc(item.stream)}/{esc(item.consumer)}: {item.pending}" for item in report.queues]
    if queues:
        blocks.append(f"{texts.REPORT_HEAD_QUEUES}\n{_bullets(queues)}")
    blocks.append(
        f"{texts.REPORT_HEAD_COLLECTED}\n"
        + texts.REPORT_COLLECTED.format(
            messages=report.collected.messages, chats=report.collected.chats
        )
    )
    if not report.models_known:
        models = [texts.REPORT_MODELS_UNKNOWN]
    else:
        models = [
            texts.REPORT_MODEL_LINE.format(
                model=esc(row.model_group),
                requests=row.requests,
                tokens=row.prompt_tokens + row.completion_tokens,
                failures=row.failures,
            )
            for row in report.models
        ]
    if models:
        blocks.append(f"{texts.REPORT_HEAD_MODELS}\n{_bullets(models)}")
    spending = morning_lines(report.spending) if report.spending is not None else []
    if spending:
        blocks.append(f"{texts.REPORT_HEAD_SPENDING}\n{_bullets(spending)}")
    jobs = [f"{esc(job.name)} — {fmt_dt(job.at, tz)}" for job in report.next_jobs[:3]]
    if jobs:
        blocks.append(f"{texts.REPORT_HEAD_NEXT}\n{_bullets(jobs)}")
    return "\n\n".join(blocks)


def _backup_lines(report: MorningReport, tz: ZoneInfo) -> str:
    backup = report.backup
    lines: list[str] = []
    if backup.last_at is None:
        lines.append(texts.REPORT_BACKUP_NONE)
    else:
        lines.append(
            texts.REPORT_BACKUP_LINE.format(
                when=fmt_dt(backup.last_at, tz),
                size=fmt_bytes(backup.last_bytes or 0),
                result=texts.REPORT_RESULT_WORDS.get(
                    backup.last_result or "", esc(backup.last_result or "—")
                ),
                kept=backup.kept,
            )
        )
    check = report.restore_check
    if check.last_at is None:
        lines.append(texts.REPORT_RESTORE_NONE)
    elif check.ok:
        lines.append(texts.REPORT_RESTORE_OK.format(when=fmt_dt(check.last_at, tz)))
    else:
        lines.append(texts.REPORT_RESTORE_FAILED.format(when=fmt_dt(check.last_at, tz)))
    return "\n".join(lines)


def _failure_lines(report: MorningReport) -> str:
    failures = report.failures
    lines: list[str] = []
    if failures.failed_jobs:
        lines.append(texts.REPORT_FAILED_JOBS.format(count=failures.failed_jobs))
    lines.extend(f"{esc(item.name)}: {item.count}" for item in failures.alerts[:MAX_LISTED])
    lines.extend(f"{esc(item.name)}: {item.count}" for item in failures.processes[:MAX_LISTED])
    return _bullets(lines) if lines else texts.REPORT_FAILURES_NONE


def _speed(item: ProcessSpeed) -> str:
    line = texts.REPORT_SPEED_LINE.format(
        process=esc(item.label or item.process),
        runs=item.runs,
        p50=fmt_duration(item.p50_ms / 1000),
        p95=fmt_duration(item.p95_ms / 1000),
    )
    if item.previous_p95_ms is not None:
        line += texts.REPORT_SPEED_WAS.format(was=fmt_duration(item.previous_p95_ms / 1000))
    return line


def _ranking(title: str, ranking: UsageRanking) -> str | None:
    parts = [f"{esc(item.name)} {item.count}" for item in ranking.most[:MAX_LISTED]]
    if ranking.never:
        parts.append(
            texts.REPORT_WEEK_NEVER.format(names=esc(", ".join(ranking.never[:MAX_LISTED])))
        )
    if ranking.idle:
        parts.append(texts.REPORT_WEEK_IDLE.format(names=esc(", ".join(ranking.idle[:MAX_LISTED]))))
    return f"{title}: " + "; ".join(parts) if parts else None


def _growth(item: GrowthLine) -> str:
    name = texts.REPORT_GROWTH_NAMES.get(item.subject)
    change = "" if item.change_percent is None else f" ({_num(item.change_percent)}%)"
    return texts.REPORT_GROWTH_LINE.format(
        subject=name or esc(item.subject),
        current=item.current
        if name is None or item.subject == "messages_per_week"
        else fmt_bytes(item.current),
        change=change,
    )


def _ratings(week: RatingsWeek) -> str | None:
    if week.up + week.down == 0:
        return None
    before = "—" if week.previous_good_percent is None else f"{_num(week.previous_good_percent)}%"
    lines = [
        texts.REPORT_RATINGS_LINE.format(
            up=week.up,
            down=week.down,
            percent=_num(week.good_percent),
            before=before,
            answers=week.answers,
        )
    ]
    lines.extend(
        texts.REPORT_RATINGS_GROUP.format(
            alias=esc(group.alias),
            cache=texts.REPORT_RATINGS_CACHE if group.cached else "",
            up=group.up,
            down=group.down,
        )
        for group in week.groups[:MAX_LISTED]
    )
    return f"{texts.REPORT_WEEK_RATINGS}\n{_bullets(lines)}"


def weekly(report: WeeklyReport, tz: ZoneInfo) -> list[str]:
    title = texts.REPORT_WEEKLY_TITLE.format(
        from_=fmt_dt(report.week_from, tz), to=fmt_dt(report.week_to, tz)
    )
    look = [finding(item, texts.REPORT_OBSERVATIONS) for item in report.observations]
    first = [title, texts.REPORT_HISTORY.format(days=report.history_days)]
    first.append(
        f"{texts.REPORT_WEEK_LOOK}\n{_bullets(look)}" if look else texts.REPORT_WEEK_NOTHING
    )
    if report.slowest:
        slowest = _bullets([_speed(item) for item in report.slowest[:MAX_LISTED]])
        first.append(f"{texts.REPORT_WEEK_SLOWEST}\n{slowest}")
    if report.slower:
        slower = _bullets([_speed(item) for item in report.slower[:MAX_LISTED]])
        first.append(f"{texts.REPORT_WEEK_SLOWER}\n{slower}")
    stats = [
        (texts.REPORT_WEEK_FAILURES, report.failures),
        (texts.REPORT_WEEK_NEW_FAILURES, report.new_failures),
    ]
    for head, items in stats:
        lines = [
            texts.REPORT_FAILURE_LINE.format(
                process=esc(i.process),
                error=esc(i.error),
                count=i.count,
                runs=i.runs,
                percent=_num(i.percent),
            )
            for i in items[:MAX_LISTED]
        ]
        if lines:
            first.append(f"{head}\n{_bullets(lines)}")
    second = [texts.REPORT_WEEK_USED]
    for name, ranking in (
        (texts.REPORT_WEEK_TOOLS, report.tools),
        (texts.REPORT_WEEK_COMMANDS, report.commands),
        (texts.REPORT_WEEK_PRESETS, report.presets),
    ):
        line = _ranking(name, ranking)
        if line is not None:
            second.append(f"• {line}")
    models = [
        texts.REPORT_WEEK_MODEL_LINE.format(
            alias=esc(m.alias),
            calls=m.calls,
            failed=m.failed,
            fallbacks=m.fallbacks,
            tokens=m.tokens_in + m.tokens_out,
        )
        for m in report.models
    ]
    if models:
        second.append(f"{texts.REPORT_WEEK_MODELS}\n{_bullets(models)}")
    spent = week_lines(report.spending)
    if spent:
        second.append(f"{texts.REPORT_WEEK_SPENDING}\n{_bullets(spent)}")
    rated = _ratings(report.ratings)
    if rated is not None:
        second.append(rated)
    third: list[str] = []
    if report.growth:
        third.append(f"{texts.REPORT_WEEK_GROWTH}\n{_bullets([_growth(g) for g in report.growth])}")
    forecasts = [
        texts.REPORT_FORECAST_LINE.format(
            volume=esc(f.volume),
            free=fmt_bytes(f.free_bytes),
            lost=fmt_bytes(max(f.lost_per_day, 0)),
            left=texts.REPORT_FORECAST_LEFT.format(days=f.days_left)
            if f.days_left is not None
            else texts.REPORT_FORECAST_STABLE,
        )
        for f in report.disk_forecasts
    ]
    if forecasts:
        third.append(f"{texts.REPORT_WEEK_FORECAST}\n{_bullets(forecasts)}")
    parts = ["\n\n".join(first)]
    if len(second) > 1:
        parts.append("\n\n".join(second))
    if third:
        parts.append("\n\n".join(third))
    return parts
