"""The storage parts and the switch as Telegram HTML. Numbers, sizes and counts only: a chat's
title never reaches these texts, and a host folder is the owner's own name for a disk."""

from homedeck_bot import texts
from homedeck_bot.fmt import esc, fmt_bytes
from homedeck_common.api import (
    StorageOverview,
    StoragePartView,
    StorageSwitchPlan,
    StorageSwitchResult,
)


def _writes(part: StoragePartView) -> str:
    if not part.active_for:
        return texts.STORAGE_SEALED
    names = ", ".join(texts.STORAGE_KIND_NAMES.get(kind, kind) for kind in part.active_for)
    return texts.STORAGE_WRITES.format(kinds=names)


def part_line(part: StoragePartView) -> str:
    if part.online:
        state = texts.STORAGE_ONLINE
    elif part.attached:
        state = texts.STORAGE_AWAY
    else:
        state = texts.STORAGE_DETACHED
    head = texts.STORAGE_PART_HEAD.format(
        number=part.number, state=state, folder=esc(part.host_path or "—")
    )
    held = texts.STORAGE_PART_HELD.format(
        chats=part.chats, messages=part.messages, size=fmt_bytes(max(part.bytes, 0))
    )
    return f"{head}\n   {_writes(part)} · {held}"


def overview(value: StorageOverview) -> str:
    lines = [texts.STORAGE_TITLE, ""]
    lines.extend(part_line(part) for part in value.parts)
    away = [part.number for part in value.parts if part.attached and not part.online]
    if away:
        lines.extend(["", texts.STORAGE_AWAY_NOTE.format(parts=", ".join(map(str, away)))])
    if value.busy:
        lines.extend(["", texts.STORAGE_BUSY])
    return "\n".join(lines)


def plan(value: StorageSwitchPlan) -> str:
    kinds = ", ".join(texts.STORAGE_KIND_NAMES.get(kind, kind) for kind in value.kinds)
    lines = [texts.STORAGE_PLAN_TITLE.format(number=value.number, kinds=kinds), ""]
    lines.extend(
        f"• {texts.STORAGE_CONSEQUENCES.get(code, esc(code))}" for code in value.consequences
    )
    lines.extend(["", f"<i>{texts.CLEANUP_PLAN_EXPIRES}</i>"])
    return "\n".join(lines)


def result(value: StorageSwitchResult) -> str:
    lines = [
        texts.STORAGE_RESULT_TITLES.get(
            value.outcome, texts.STORAGE_RESULT_TITLES["failed"]
        ).format(number=value.number)
    ]
    for step in value.steps:
        name = texts.STORAGE_KIND_NAMES.get(step.kind, step.kind)
        if step.outcome == "not_run":
            lines.append(texts.STORAGE_STEP_NOT_RUN.format(name=name))
        elif step.outcome == "ok":
            lines.append(
                texts.STORAGE_STEP_OK.format(
                    name=name, chats=step.chats, files=step.files, size=fmt_bytes(step.bytes)
                )
            )
        else:
            reason = texts.STORAGE_REASONS.get(step.reason or "", esc(step.reason or "?"))
            lines.append(texts.STORAGE_STEP_FAILED.format(name=name, reason=reason))
    if value.collector_may_finish:
        lines.append(texts.STORAGE_MAY_FINISH)
    return "\n".join(lines)
