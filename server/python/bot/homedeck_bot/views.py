"""API models rendered as Telegram HTML for the owner. Anything that came from a chat, a
model or a service is escaped here; nothing is logged."""

import re
from collections import defaultdict
from collections.abc import Sequence
from datetime import datetime
from typing import Final
from zoneinfo import ZoneInfo

from homedeck_bot import texts
from homedeck_bot.fmt import (
    esc,
    esc_attr,
    fmt_age,
    fmt_bytes,
    fmt_dt,
    fmt_duration,
    markdown_to_html,
    truncate,
)
from homedeck_common.api import (
    AskResponse,
    ChatView,
    DigestView,
    HotItem,
    InterestsView,
    JobView,
    MediaQueues,
    MediaStatusCount,
    QueueDepth,
    SearchHit,
    SettingsView,
    StatusReport,
    UsageReport,
)
from homedeck_common.ctl import CollectorChat
from homedeck_common.events import Alert


def _queues(queues: Sequence[QueueDepth], only_busy: bool) -> list[str]:
    lines: list[str] = []
    for queue in queues:
        if only_busy and not (queue.pending or queue.ack_pending or queue.redelivered):
            continue
        extra = f", в работе {queue.ack_pending}" if queue.ack_pending else ""
        extra += f", повторов {queue.redelivered}" if queue.redelivered else ""
        lines.append(f"• {esc(queue.consumer)} ({esc(queue.stream)}): ждут {queue.pending}{extra}")
    return lines


def _collector_chat(chat: CollectorChat, now: datetime) -> str:
    progress = ""
    if chat.backfill_progress is not None and chat.phase in {"head_backfill", "catch_up"}:
        progress = f", {chat.backfill_progress * 100:.0f}%"
    contact = f", контакт {fmt_age(chat.last_contact_at, now)}" if chat.last_contact_at else ""
    problem = f"\n   ⚠️ {esc(truncate(chat.error, 120))}" if chat.error else ""
    return (
        f"• {esc(truncate(chat.title, 36))}: {esc(chat.phase)}, последний id {chat.last_id}"
        f"{progress}{contact}{problem}"
    )


def status(report: StatusReport, tz: ZoneInfo) -> str:
    lines = [texts.STATUS_TITLE]
    if report.version:
        lines.append(f"Версия: {esc(report.version)}")
    lines += [f"Время работы: {fmt_duration(report.uptime_s)}", ""]
    lines.append("<b>Сервисы</b>")
    for service in report.services:
        icon = texts.SERVICE_STATES.get(service.state, "⚪")
        seen = (
            fmt_age(service.last_heartbeat, report.at) if service.last_heartbeat else "нет сигнала"
        )
        lines.append(f"{icon} {esc(service.service)} — {seen}")
    lines.append("")
    collector = report.collector
    if collector is None:
        lines.append(texts.STATUS_NO_COLLECTOR)
    else:
        seen = (
            f" (данные {fmt_age(report.collector_seen_at, report.at)})"
            if report.collector_seen_at
            else ""
        )
        lines.append(f"<b>Сборщик:</b> {esc(collector.run_state)}{seen}")
        lines.extend(_collector_chat(chat, report.at) for chat in collector.chats)
        lines.extend(
            f"⏳ FloodWait {wait.seconds} с (чат {wait.chat_id})" for wait in collector.flood_waits
        )
        lines.extend(f"⚠️ {esc(truncate(warning, 160))}" for warning in collector.warnings)
    busy = _queues(report.queues, only_busy=True)
    lines.append("")
    lines.append("<b>Очереди</b>" + ("" if busy else ": пусто"))
    lines.extend(busy)
    if report.disk is not None:
        used = report.disk.total_bytes - report.disk.free_bytes
        percent = used * 100 // report.disk.total_bytes if report.disk.total_bytes else 0
        lines.append(
            f"\n<b>Диск:</b> свободно {fmt_bytes(report.disk.free_bytes)} из "
            f"{fmt_bytes(report.disk.total_bytes)} (занято {percent}%)"
        )
    gpu = report.gpu
    holder = esc(gpu.holder) if gpu.holder else "свободен"
    window = "сейчас ночное окно" if gpu.in_night_window else "вне ночного окна"
    lines.append(f"<b>GPU:</b> {holder}; окно {esc(gpu.night_window)}, {window}")
    if report.failed_jobs_24h:
        lines.append(f"❗ Упавших задач за сутки: {report.failed_jobs_24h}")
    if report.last_wake is not None:
        wake = report.last_wake
        lines.append(
            f"Последнее пробуждение: {fmt_dt(wake.at, tz)}, простой {fmt_duration(wake.downtime_s)}"
        )
    lines.append(f"\n<i>{fmt_dt(report.at, tz)}</i>")
    return "\n".join(lines)


def chat_card(chat: ChatView, tz: ZoneInfo) -> str:
    title = esc(chat.title or chat.name or chat.reference)
    lines = [f"<b>{title}</b>"]
    if chat.username:
        lines.append(f"@{esc(chat.username)}")
    lines.append(
        f"Тип: {esc(chat.kind or '—')} · id: {chat.chat_id if chat.chat_id is not None else '—'}"
    )
    state = "на паузе" if chat.paused else ("включён" if chat.enabled else "выключен")
    lines.append(f"Состояние: {state}, фаза: {esc(chat.phase or '—')}")
    lines.append(f"Сообщений: {chat.messages}")
    lines.append(f"Первое: {fmt_dt(chat.first_at, tz)}\nПоследнее: {fmt_dt(chat.last_at, tz)}")
    if chat.lag_s is not None:
        lines.append(f"Отставание: {fmt_duration(chat.lag_s)}")
    lines.append(f"local_only: {'да' if chat.local_only else 'нет'}")
    lines.append("Теги: " + (", ".join(esc(tag) for tag in chat.tags) if chat.tags else "—"))
    if chat.resolution:
        lines.append(f"Разрешение ссылки: {esc(chat.resolution)}")
    return "\n".join(lines)


def chats_overview(chats: Sequence[ChatView]) -> str:
    active = sum(1 for chat in chats if chat.enabled and not chat.paused)
    return f"{texts.CHATS_TITLE}\nВсего: {len(chats)}, собирается: {active}"


_MATCH = re.compile(r"«(.*?)»")


def search_hit(number: int, hit: SearchHit, tz: ZoneInfo) -> str:
    snippet = _MATCH.sub(lambda m: f"<b>{m.group(1)}</b>", esc(truncate(hit.snippet, 400)))
    kind = "" if hit.kind == "text" else f" [{esc(hit.kind)}]"
    copies = f" · копий: {hit.copies} в {hit.copy_chats} чатах" if hit.copies > 1 else ""
    link = f'<a href="{esc_attr(hit.link)}">открыть</a>' if hit.link else "ссылки нет"
    if hit.link and not hit.link_public:
        link += " (только участникам чата)"
    return (
        f"<b>{number}. {esc(truncate(hit.chat_title, 40))}</b>{kind} · "
        f"{fmt_dt(hit.date, tz)}{copies}\n"
        f"{snippet}\n{link}"
    )


def search_page(hits: Sequence[SearchHit], first_number: int, tz: ZoneInfo, total: int) -> str:
    body = "\n\n".join(search_hit(first_number + i, hit, tz) for i, hit in enumerate(hits))
    return f"<i>Найдено: {total}</i>\n\n{body}"


def hot(items: Sequence[HotItem]) -> str:
    if not items:
        return texts.HOT_EMPTY
    blocks: list[str] = ["<b>Горячие темы</b>"]
    for index, item in enumerate(items, start=1):
        trend = f", тренд z={item.z_trend:+.1f}" if item.z_trend is not None else ""
        chats = ", ".join(esc(truncate(chat, 24)) for chat in item.chats[:3])
        links = " ".join(
            f'<a href="{esc_attr(link)}">[{i}]</a>'
            for i, link in enumerate(item.sample_links[:3], 1)
        )
        blocks.append(
            f"<b>{index}. {esc(truncate(item.title, 120))}</b>\n"
            f"счёт {item.score:.1f} · сообщений {item.messages} · авторов {item.authors}{trend}\n"
            f"{chats}\n{links}".rstrip()
        )
    return "\n\n".join(blocks)


def ask_answer(response: AskResponse, tz: ZoneInfo) -> str:
    verified = {c.n: c.link for c in response.citations if c.link}
    body = markdown_to_html(
        response.answer_md, citation_links=verified, trusted_urls=frozenset(verified.values())
    )
    parts = [body]
    if response.unverified_citations:
        markers = ", ".join(esc(marker) for marker in response.unverified_citations)
        parts.append(texts.ASK_UNVERIFIED.format(markers=markers))
    if response.citations:
        lines = [texts.ASK_SOURCES]
        for citation in sorted(response.citations, key=lambda c: c.n):
            when = fmt_dt(citation.date, tz)
            title = esc(truncate(citation.chat_title, 40))
            if citation.link:
                lines.append(
                    f'[{citation.n}] <a href="{esc_attr(citation.link)}">{title}</a> · {when}'
                )
            else:
                lines.append(f"[{citation.n}] {title} · {when} (ссылки нет)")
        parts.append("\n".join(lines))
    footer = f"<i>{esc(response.model)}"
    footer += ", из кэша" if response.cached else ""
    footer += (
        f" · вызовов инструментов: {response.tool_calls} · {response.took_ms / 1000:.1f} с</i>"
    )
    parts.append(footer)
    return "\n\n".join(parts)


def digest_card(view: DigestView, tz: ZoneInfo) -> str:
    status_name = texts.DIGEST_STATUS_NAMES.get(view.status.value, view.status.value)
    visible = [item for item in view.items if not item.removed]
    lines = [
        f"<b>Дайджест №{view.id}</b> — {status_name}",
        *([f"«{esc(truncate(view.title, 120))}»"] if view.title else []),
        f"Канал: {esc(view.target)}",
        f"Период: {fmt_dt(view.period_from, tz)} — {fmt_dt(view.period_to, tz)}",
        f"Пунктов: {len(visible)}",
    ]
    if view.publish_at is not None:
        lines.append(f"Публикация: {fmt_dt(view.publish_at, tz)}")
    if view.telegraph_url:
        lines.append(f'<a href="{esc_attr(view.telegraph_url)}">{texts.TELEGRAPH_LINK}</a>')
    return "\n".join(lines)


def digests_list(views: Sequence[DigestView], mode: str, hours: int, tz: ZoneInfo) -> str:
    lines = [f"<b>Дайджесты</b>\nРежим: <b>{esc(mode)}</b>"]
    if mode == "auto":
        lines[0] += f" (публикация через {hours} ч)"
    if not views:
        lines.append(texts.DIGESTS_EMPTY)
    for view in views:
        status_name = texts.DIGEST_STATUS_NAMES.get(view.status.value, view.status.value)
        lines.append(
            f"№{view.id} · {status_name} · {esc(view.target)} · {fmt_dt(view.created_at, tz)}"
            + (f"\n   «{esc(truncate(view.title, 80))}»" if view.title else "")
        )
    return "\n".join(lines)


def jobs(items: Sequence[JobView], tz: ZoneInfo) -> str:
    if not items:
        return texts.JOBS_EMPTY
    blocks = ["<b>Расписание</b>"]
    for job in items:
        flag = "" if job.enabled else " (выключена)"
        result = f"\n   итог: {esc(truncate(job.last_result, 100))}" if job.last_result else ""
        blocks.append(
            f"<b>{esc(job.name)}</b>{flag}\n   {esc(job.cron)} ({esc(job.timezone)})\n"
            f"   прошлый: {fmt_dt(job.last_run_at, tz)}\n"
            f"   следующий: {fmt_dt(job.next_run_at, tz)}{result}"
        )
    return "\n".join(blocks)


def _media_count(row: MediaStatusCount) -> str:
    name = texts.MEDIA_STATUS_NAMES.get(row.status, row.status)
    reason = texts.MEDIA_WAIT_REASONS.get(row.reason, row.reason) if row.reason else ""
    return f"{esc(name)}{f' {esc(reason)}' if reason else ''}: {row.count}"


def media(queues: MediaQueues, tz: ZoneInfo) -> str:
    lines = [texts.MEDIA_TITLE, ""]
    busy = _queues(queues.queues, only_busy=False)
    lines.append("<b>Очереди</b>")
    lines.extend(busy or ["пусто"])
    for title, rows in (("Медиа", queues.by_status), ("Ссылки", queues.links_by_status)):
        grouped: dict[str, list[str]] = defaultdict(list)
        for row in rows:
            grouped[row.kind].append(_media_count(row))
        if grouped:
            lines.append(f"\n<b>{title}</b>")
            lines.extend(f"• {esc(kind)} — {', '.join(items)}" for kind, items in grouped.items())
    if queues.recent_errors:
        lines.append("\n<b>Последние ошибки</b>")
        lines.extend(
            f"• {fmt_dt(error.at, tz)} {esc(error.stage)} {esc(truncate(error.key, 24))}: "
            f"{esc(truncate(error.error, 120))}"
            for error in queues.recent_errors[:10]
        )
    return "\n".join(lines)


def usage(day: UsageReport, week: UsageReport) -> str:
    lines = [texts.USAGE_TITLE]
    for title, report in (("За сутки", day), ("За неделю", week)):
        lines.append(f"\n<b>{title}</b>")
        if not report.rows:
            lines.append(texts.USAGE_EMPTY)
        for row in report.rows:
            fails = f", ошибок {row.failures}" if row.failures else ""
            lines.append(
                f"• {esc(row.provider)} / {esc(row.model_group)}: {row.requests} запр., "
                f"{row.prompt_tokens}+{row.completion_tokens} ток.{fails}"
            )
    return "\n".join(lines)


def interests(view: InterestsView) -> str:
    if not view.topics:
        return texts.INTERESTS_EMPTY
    lines = [f"<b>Профиль интересов</b>\nПорог релевантности: {view.threshold:.2f}"]
    lines.extend(
        f"\n<b>{esc(topic.name)}</b> — {esc(truncate(topic.description, 140))}\n"
        f"   примеров: +{len(topic.positive)} / −{len(topic.negative)}; "
        f"из кнопок: +{topic.learned_positive} / −{topic.learned_negative}"
        for topic in view.topics
    )
    return "\n".join(lines)


def settings(view: SettingsView, tz: ZoneInfo) -> str:
    lines = [
        texts.SETTINGS_TITLE,
        f"Часовой пояс: {esc(view.timezone)}",
        f"Режим дайджестов: <b>{esc(view.digest_mode.value)}</b>",
        f"Автопубликация через: {view.auto_publish_after_hours} ч",
        f"Канал по умолчанию: {esc(view.default_target or '—')}",
        f"Порог релевантности: {view.relevance_threshold:.2f}",
    ]
    if view.schedules:
        lines.append("\n<b>Расписания</b>")
        for job in view.schedules:
            flag = "" if job.enabled else " (выключено)"
            lines.append(
                f"• {esc(job.name)}{flag}: {esc(job.cron)}, следующий {fmt_dt(job.next_run_at, tz)}"
            )
    return "\n".join(lines)


ALERT_CODE_DISK_FREED: Final = "disk_freed"
_DISK_FREED: Final = re.compile(r"freed (\d+) GB: deleted (\d+) parts")


def alert(alert: Alert, repeats: int) -> str:
    emoji = texts.ALERT_EMOJI.get(alert.level.value, "ℹ️")
    suffix = f"\n{texts.ALERT_REPEATED.format(count=repeats)}" if repeats else ""
    freed = _DISK_FREED.search(alert.message) if alert.code == ALERT_CODE_DISK_FREED else None
    if freed is not None:
        body = texts.ALERT_DISK_FREED.format(gigabytes=freed[1], parts=freed[2])
        return f"{emoji} {body}{suffix}"
    return f"{emoji} <b>{esc(alert.service)}</b> · {esc(alert.code)}\n{esc(alert.message)}{suffix}"
