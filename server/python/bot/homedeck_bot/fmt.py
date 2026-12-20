"""Text helpers: HTML escaping, times in the owner's zone, sizes, splitting at Telegram's
4096-character limit, and a safe Markdown-to-Telegram-HTML conversion for model answers."""

import html
import re
from collections.abc import Mapping
from datetime import datetime, timedelta
from typing import Final
from zoneinfo import ZoneInfo

TELEGRAM_LIMIT: Final = 4096
SAFE_LIMIT: Final = 3900

_TAG = re.compile(r"</?(b|i|u|s|a|code|pre|blockquote)(\s[^>]*)?>")
_ANY_TAG = re.compile(r"<[^>]+>")


def esc(text: str) -> str:
    return html.escape(text, quote=False)


def esc_attr(text: str) -> str:
    return html.escape(text, quote=True)


def strip_tags(markup: str) -> str:
    return html.unescape(_ANY_TAG.sub("", markup))


def fmt_dt(moment: datetime | None, tz: ZoneInfo) -> str:
    """Full moment with seconds and the zone named (conventions: never a date without time)."""
    if moment is None:
        return "—"
    return moment.astimezone(tz).strftime("%d.%m.%Y %H:%M:%S %Z")


def fmt_duration(seconds: float) -> str:
    total = max(int(seconds), 0)
    days, rest = divmod(total, 86400)
    hours, rest = divmod(rest, 3600)
    minutes, secs = divmod(rest, 60)
    parts: list[str] = []
    if days:
        parts.append(f"{days} д")
    if hours:
        parts.append(f"{hours} ч")
    if minutes and not days:
        parts.append(f"{minutes} мин")
    if not parts:
        parts.append(f"{secs} с" if not minutes else f"{minutes} мин")
    return " ".join(parts)


def fmt_age(moment: datetime | None, now: datetime) -> str:
    if moment is None:
        return "—"
    return f"{fmt_duration((now - moment).total_seconds())} назад"


def fmt_bytes(count: int) -> str:
    value = float(count)
    for unit in ("Б", "КБ", "МБ", "ГБ", "ТБ"):
        if value < 1024 or unit == "ТБ":
            return f"{value:.0f} {unit}" if unit == "Б" else f"{value:.1f} {unit}"
        value /= 1024
    return f"{count} Б"


def fmt_timedelta(delta: timedelta) -> str:
    return fmt_duration(delta.total_seconds())


def truncate(text: str, limit: int) -> str:
    return text if len(text) <= limit else text[: max(limit - 1, 0)].rstrip() + "…"


def split_html(markup: str, limit: int = SAFE_LIMIT) -> list[str]:
    """Splits at line boundaries into parts of at most `limit` characters. A `<pre>` block
    that spans a cut is closed and reopened so every part is valid HTML."""
    parts: list[str] = []
    current: list[str] = []
    size = 0
    in_pre = False

    def flush() -> None:
        nonlocal current, size
        if not current:
            return
        text = "".join(current).rstrip("\n")
        if in_pre:
            text += "</pre>"
        if text.strip():
            parts.append(text)
        current = ["<pre>"] if in_pre else []
        size = 5 if in_pre else 0

    for line in markup.splitlines(keepends=True):
        pieces = [line[i : i + limit - 12] for i in range(0, len(line), limit - 12)] or [line]
        for piece in pieces:
            if size + len(piece) + (6 if in_pre else 0) > limit:
                flush()
            current.append(piece)
            size += len(piece)
        if "<pre>" in line and "</pre>" not in line.split("<pre>")[-1]:
            in_pre = True
        if "</pre>" in line:
            in_pre = False
    final = "".join(current).rstrip("\n")
    if final.strip() and final != "<pre>":
        parts.append(final)
    return parts


def is_balanced(markup: str) -> bool:
    stack: list[str] = []
    for match in _TAG.finditer(markup):
        tag = match.group(1)
        if match.group(0).startswith("</"):
            if not stack or stack.pop() != tag:
                return False
        else:
            stack.append(tag)
    return not stack


_FENCE = re.compile(r"```[^\n]*\n(.*?)```", re.DOTALL)
_INLINE_CODE = re.compile(r"`([^`\n]+)`")
_LINK = re.compile(r"\[([^\]\n]+)\]\((https?://[^\s)]+)\)")
_BOLD = re.compile(r"\*\*(?=\S)(.+?)(?<=\S)\*\*|__(?=\S)(.+?)(?<=\S)__")
_ITALIC_STAR = re.compile(r"(?<![\w*])\*(?=[^\s*])(.+?)(?<=[^\s*])\*(?![\w*])")
_ITALIC_UNDER = re.compile(r"(?<![\w_])_(?=[^\s_])(.+?)(?<=[^\s_])_(?![\w_])")
_STRIKE = re.compile(r"~~(?=\S)(.+?)(?<=\S)~~")
_CITE = re.compile(r"\[(\d{1,3})\]")
_PLACEHOLDER = re.compile("\x00(\\d+)\x00")


def markdown_to_html(
    markdown: str,
    citation_links: Mapping[int, str] | None = None,
    trusted_urls: frozenset[str] = frozenset(),
) -> str:
    """Model Markdown to the small HTML subset Telegram accepts.

    Only links whose URL is among `trusted_urls` (a citation's link) become clickable; any
    other link a model wrote is shown as its text plus the host, so a page's text cannot plant
    a phishing link. `[n]` markers become links only for verified citations in
    `citation_links`. Falls back to plain escaped text if the result is not well-formed.
    """
    links = citation_links or {}
    stash: list[str] = []

    def hold(markup: str) -> str:
        stash.append(markup)
        return f"\x00{len(stash) - 1}\x00"

    text = markdown.replace("\x00", "")
    text = _FENCE.sub(lambda m: hold(f"<pre>{esc(m.group(1).rstrip())}</pre>"), text)
    text = _INLINE_CODE.sub(lambda m: hold(f"<code>{esc(m.group(1))}</code>"), text)

    def link(match: re.Match[str]) -> str:
        label, url = match.group(1), match.group(2)
        if url in trusted_urls:
            return hold(f'<a href="{esc_attr(url)}">{esc(label)}</a>')
        host = re.sub(r"^https?://([^/\s]+).*$", r"\1", url)
        return hold(f"{esc(label)} ({esc(host)})")

    text = _LINK.sub(link, text)

    def cite(match: re.Match[str]) -> str:
        number = int(match.group(1))
        target = links.get(number)
        if target is None:
            return match.group(0)
        return hold(f'<a href="{esc_attr(target)}">[{number}]</a>')

    text = _CITE.sub(cite, text)
    text = esc(text)

    lines: list[str] = []
    for raw in text.split("\n"):
        line = raw
        heading = re.match(r"^\s{0,3}#{1,6}\s+(.*)$", line)
        bullet = re.match(r"^\s*[-*+]\s+(.*)$", line)
        quote = re.match(r"^\s*&gt;\s?(.*)$", line)
        if heading:
            line = f"<b>{heading.group(1)}</b>"
        elif bullet:
            line = f"• {bullet.group(1)}"
        elif quote:
            line = f"▎{quote.group(1)}"
        line = _BOLD.sub(lambda m: f"<b>{m.group(1) or m.group(2)}</b>", line)
        line = _STRIKE.sub(lambda m: f"<s>{m.group(1)}</s>", line)
        line = _ITALIC_STAR.sub(lambda m: f"<i>{m.group(1)}</i>", line)
        line = _ITALIC_UNDER.sub(lambda m: f"<i>{m.group(1)}</i>", line)
        lines.append(line)
    result = "\n".join(lines)
    for _ in range(3):
        result = _PLACEHOLDER.sub(lambda m: stash[int(m.group(1))], result)
    if not is_balanced(result):
        return esc(markdown)
    return result
