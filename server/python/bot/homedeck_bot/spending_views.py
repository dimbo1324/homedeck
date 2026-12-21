"""The spending guard as Telegram HTML (Q73 item 9): today's tokens against the limits, and the
figures the morning and the weekly report carry. Aliases and models are names from the system's
own configuration, escaped all the same."""

from homedeck_bot import texts
from homedeck_bot.fmt import esc
from homedeck_common.api import (
    AliasSpending,
    ChainFigure,
    ChainState,
    SpendingReport,
    SpendingWeek,
)


def _percent(value: float | None) -> str:
    if value is None:
        return "—"
    return str(int(value)) if value == int(value) else f"{value:.1f}"


def _status(alias: AliasSpending) -> str:
    return texts.SPENDING_STATUS_WORDS.get(alias.status.value, esc(alias.status.value))


def _alias_line(alias: AliasSpending) -> str:
    tokens = alias.tokens_in + alias.tokens_out
    if alias.limit is not None:
        return texts.SPENDING_LINE_LIMIT.format(
            alias=esc(alias.alias),
            tokens=tokens,
            limit=alias.limit,
            percent=_percent(alias.percent),
            status=_status(alias),
        )
    return texts.SPENDING_LINE_PLAIN.format(
        alias=esc(alias.alias), tokens=tokens, status=_status(alias)
    )


def _chain_state(chain: ChainFigure) -> str:
    return texts.SPENDING_CHAIN_WORDS.get(chain.state.value, esc(chain.state.value))


def spending(report: SpendingReport) -> str:
    lines = [texts.SPENDING_TITLE.format(day=esc(report.day), zone=esc(report.zone))]
    if not report.aliases:
        lines.append(texts.SPENDING_EMPTY)
    for alias in report.aliases:
        lines.append(_alias_line(alias))
        lines.append(
            texts.SPENDING_CALLS.format(
                calls=alias.calls,
                tokens_in=alias.tokens_in,
                tokens_out=alias.tokens_out,
                refused=alias.refused,
            )
        )
        if alias.estimated_calls:
            lines.append(
                texts.SPENDING_ESTIMATED.format(
                    calls=alias.estimated_calls, tokens=alias.estimated_tokens
                )
            )
        lines.extend(
            texts.SPENDING_MODEL_LINE.format(
                model=esc(model.model) if model.model else texts.SPENDING_MODEL_UNNAMED,
                calls=model.calls,
                tokens=model.tokens,
            )
            for model in alias.models
        )
    if report.chains:
        lines.append(f"\n{texts.SPENDING_CHAINS}")
        lines.extend(
            texts.SPENDING_CHAIN_LINE.format(
                alias=esc(chain.alias),
                state=_chain_state(chain),
                clean=chain.clean,
                degraded=chain.degraded,
                exhausted=chain.exhausted,
            )
            for chain in report.chains
        )
    lines.append(f"\n{texts.SPENDING_WARN_AT.format(percent=report.warn_percent)}")
    return "\n".join(lines)


def morning_lines(report: SpendingReport) -> list[str]:
    """One line per alias that has a limit or was used, and per chain that is not in order."""
    lines: list[str] = []
    for alias in report.aliases:
        tokens = alias.tokens_in + alias.tokens_out
        if alias.limit is not None:
            lines.append(
                texts.REPORT_SPENDING_LINE.format(
                    alias=esc(alias.alias),
                    tokens=tokens,
                    limit=alias.limit,
                    percent=_percent(alias.percent),
                    status=_status(alias),
                )
            )
        elif tokens:
            lines.append(
                texts.REPORT_SPENDING_LINE_PLAIN.format(
                    alias=esc(alias.alias), tokens=tokens, status=_status(alias)
                )
            )
    lines.extend(
        texts.REPORT_SPENDING_CHAIN.format(alias=esc(chain.alias), state=_chain_state(chain))
        for chain in report.chains
        if chain.state is not ChainState.OK
    )
    return lines


def week_lines(weeks: list[SpendingWeek]) -> list[str]:
    return [
        texts.REPORT_WEEK_SPENDING_LINE.format(
            alias=esc(week.alias),
            tokens=week.tokens,
            at_limit=week.days_at_limit,
            warned=week.days_warned,
            refused=week.refused,
            degraded=week.degraded,
            exhausted=week.exhausted,
        )
        for week in weeks
    ]
