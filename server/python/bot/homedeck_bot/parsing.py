"""Reading what the owner typed: command arguments, periods, references, phone, login code."""

import re
from typing import Final

_PERIOD_TAIL = re.compile(
    r"(?:^|\s)((?:за\s+|в\s+|last\s+|past\s+|this\s+)?"
    r"(?:(?:последн\w+|прошл\w+|эт\w+)\s+)?(?:\d+\s+)?"
    r"(?:сегодня|вчера|today|yesterday|24h|"
    r"(?:день|дня|дней|недел\w+|месяц\w*|год|года|лет|day|days|week|weeks|month|months|year|years)))\s*$",
    re.IGNORECASE,
)
_REFERENCE: Final = re.compile(
    r"^(?:@[A-Za-z0-9_]{4,32}|(?:https?://)?(?:t|telegram)\.me/\S+|-?\d{5,20})$", re.IGNORECASE
)
_PHONE: Final = re.compile(r"^\+?\d{7,15}$")
_CODE: Final = re.compile(r"^\d(?:[\s.,_\-]+\d){4,7}$")
_SERVICE: Final = re.compile(r"^[a-z][a-z0-9_-]{1,40}$")
_CHANNEL: Final = re.compile(r"^(?:@[A-Za-z0-9_]{4,32}|-100\d{5,15})$")
HOT_PERIODS: Final = {"day": "last day", "week": "last week", "month": "last month"}


def split_search(argument: str) -> tuple[str, str | None]:
    """`/search query | period`, or a period phrase at the very end of the text."""
    text = argument.strip()
    if "|" in text:
        query, _, period = text.rpartition("|")
        if query.strip() and period.strip():
            return query.strip(), period.strip()
    match = _PERIOD_TAIL.search(text)
    if match and text[: match.start(1)].strip():
        return text[: match.start(1)].strip(), match.group(1).strip()
    return text, None


def is_channel(token: str) -> bool:
    return bool(_CHANNEL.match(token))


def split_digest_args(argument: str) -> tuple[str | None, str | None]:
    """`/digest [period words] [@channel]`: the channel is the last token if it looks like one."""
    tokens = argument.split()
    target: str | None = None
    if tokens and is_channel(tokens[-1]):
        target = tokens.pop()
    period = " ".join(tokens) or None
    return period, target


def is_reference(text: str) -> bool:
    return bool(_REFERENCE.match(text.strip()))


def is_invitation(text: str) -> bool:
    lowered = text.lower()
    return "t.me/+" in lowered or "joinchat/" in lowered


def normalize_phone(text: str) -> str | None:
    digits = re.sub(r"[\s\-().]", "", text.strip())
    return digits if _PHONE.match(digits) else None


def has_code_separators(text: str) -> bool:
    return bool(_CODE.match(text.strip()))


def looks_like_bare_code(text: str) -> bool:
    return bool(re.fullmatch(r"\d{5,8}", text.strip()))


def normalize_service(text: str) -> str | None:
    value = text.strip().lower()
    return value if _SERVICE.match(value) else None


def parse_count(text: str, default: int, low: int, high: int) -> int:
    try:
        value = int(text)
    except ValueError:
        return default
    return min(max(value, low), high)


def parse_tags(text: str) -> list[str]:
    if text.strip() in {"-", ""}:
        return []
    seen: dict[str, None] = {}
    for raw in re.split(r"[,\n;]", text):
        tag = raw.strip().lstrip("#").lower()
        if tag and len(tag) <= 40:
            seen.setdefault(tag, None)
    return list(seen)
