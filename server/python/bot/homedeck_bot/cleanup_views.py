"""The cleanup and the backup as Telegram HTML. Sizes and counts only: a path or a chat's title
never reaches these texts, and neither does a reason beyond the server's fixed words."""

from collections.abc import Sequence

from homedeck_bot import texts
from homedeck_bot.fmt import esc, fmt_bytes
from homedeck_common.api import (
    BackupResult,
    CleanupOverview,
    CleanupPlan,
    CleanupResult,
    CleanupTarget,
    CleanupTargetView,
)


def _name(target: CleanupTarget) -> str:
    return texts.CLEANUP_TARGET_NAMES[target.value]


def _line(view: CleanupTargetView, mark: str = "•") -> str:
    unit = texts.CLEANUP_TARGET_UNITS[view.target.value]
    problem = f" ⚠️ {esc(view.error)}" if view.error else ""
    return f"{mark} {_name(view.target)} — {fmt_bytes(view.bytes)}, {view.items} {unit}{problem}"


def overview(view: CleanupOverview, mask: int, order: Sequence[str]) -> str:
    lines = [texts.CLEANUP_TITLE, ""]
    by_target = {item.target.value: item for item in view.targets}
    for index, name in enumerate(order):
        item = by_target.get(name)
        if item is None:
            continue
        mark = "☑" if mask & (1 << index) else "☐"
        lines.append(_line(item, mark))
    if view.busy:
        lines.extend(["", texts.CLEANUP_BUSY])
    return "\n".join(lines)


def plan(value: CleanupPlan) -> str:
    lines = [texts.CLEANUP_PLAN_REMOVE]
    lines.extend(_line(item) for item in value.remove)
    if value.keep:
        lines.extend(["", texts.CLEANUP_PLAN_KEEP])
        lines.extend(_line(item) for item in value.keep)
    if value.consequences:
        lines.extend(["", texts.CLEANUP_PLAN_MEANS])
        lines.extend(f"• {consequence_text(code)}" for code in value.consequences)
    lines.extend(["", f"<i>{texts.CLEANUP_PLAN_EXPIRES}</i>"])
    return "\n".join(lines)


def consequence_text(code: str) -> str:
    return texts.CLEANUP_CONSEQUENCES.get(code, esc(code))


def result(value: CleanupResult) -> str:
    lines = [texts.CLEANUP_RESULT_TITLES.get(value.outcome, texts.CLEANUP_RESULT_TITLES["failed"])]
    for step in value.steps:
        name = _name(step.target)
        if step.outcome == "ok":
            lines.append(
                texts.CLEANUP_STEP_OK.format(
                    name=name,
                    size=fmt_bytes(step.bytes),
                    items=step.items,
                    unit=texts.CLEANUP_TARGET_UNITS[step.target.value],
                )
            )
        else:
            reason = texts.CLEANUP_REASONS.get(step.reason or "", esc(step.reason or "?"))
            lines.append(texts.CLEANUP_STEP_FAILED.format(name=name, reason=reason))
    return "\n".join(lines)


def backup(value: BackupResult) -> str:
    lines = [
        texts.BACKUP_TITLE,
        (
            f"Всего {fmt_bytes(value.bytes)} в {len(value.volumes)} томах, "
            f"{value.rows} строк, {value.took_s:.0f} с."
        ),
    ]
    lines.extend(f"• том {volume.number}: {fmt_bytes(volume.bytes)}" for volume in value.volumes)
    logs = value.logs
    if logs.outcome == "ok":
        lines.append(f"Логи: {fmt_bytes(logs.bytes)} в {logs.volumes} томах.")
    elif logs.outcome == "failed":
        lines.append(texts.BACKUP_LOGS_FAILED.format(reason=esc(logs.reason or "?")))
    return "\n".join(lines)
