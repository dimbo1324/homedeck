"""URLs in messages (spec F-LN-1), mirroring `knowledge-core/src/urls.rs`: found in the text,
normalised (no `utm_*`, `fbclid`, `gclid`, fragment; lower-case host; no default port),
hashed, and recognised as `t.me` message links. A change in one language is a change in the
other. The normaliser reproduces the WHATWG serialisation the Rust `url` crate produces for
http(s) URLs: dot segments resolved, path and query percent-encoded the same way."""

import hashlib
import ipaddress
import re
from dataclasses import dataclass
from typing import Final
from urllib.parse import unquote

TRACKING_PREFIXES: Final = ("utm_",)
TRACKING_KEYS: Final = frozenset(
    {"fbclid", "gclid", "yclid", "mc_cid", "mc_eid", "igshid", "si", "ref_src", "_hsenc"}
)
DEFAULT_PORTS: Final = {"http": 80, "https": 443}
I64_MIN: Final = -(2**63)
I64_MAX: Final = 2**63 - 1

_URL_PATTERN = re.compile(r"\b(?:https?://|www\.|t\.me/)[^\s<>\"'«»]+", re.IGNORECASE)
_SCHEME = re.compile(r"^([A-Za-z][A-Za-z0-9+.\-]*):(.*)$", re.DOTALL)
_FORBIDDEN_HOST_CHARS = frozenset(' #/:<>?@[\\]^|%"`{}')
_PATH_ENCODE = frozenset(' "<>`?{}#')
_I64 = re.compile(r"^[+-]?\d+$")
_STRIP = "".join(chr(code) for code in range(0x21))


def looks_like_url(token: str) -> bool:
    lowered = token.lower()
    return lowered.startswith(("http://", "https://", "www.", "t.me/"))


def extract(text: str) -> list[str]:
    """Every URL in a text, trailing punctuation removed, in order of appearance."""
    return [match.group(0).rstrip(".,;:!?)]}") for match in _URL_PATTERN.finditer(text)]


@dataclass(frozen=True, slots=True)
class _Parts:
    scheme: str
    userinfo: str | None
    host: str
    port: int | None
    path: str
    query: str | None


def _percent_encode(text: str, extra: frozenset[str]) -> str:
    out: list[str] = []
    for char in text:
        code = ord(char)
        if code < 0x21 or code > 0x7E or char in extra:
            out.extend(f"%{byte:02X}" for byte in char.encode("utf-8"))
        else:
            out.append(char)
    return "".join(out)


def _form_encode(text: str) -> str:
    out: list[str] = []
    for byte in text.encode("utf-8"):
        char = chr(byte)
        if char.isascii() and (char.isalnum() or char in "*-._"):
            out.append(char)
        elif char == " ":
            out.append("+")
        else:
            out.append(f"%{byte:02X}")
    return "".join(out)


def _form_decode(text: str) -> str:
    return unquote(text.replace("+", " "), errors="replace")


def _normalize_host(raw: str) -> str | None:
    if raw.startswith("[") and raw.endswith("]"):
        try:
            return f"[{ipaddress.IPv6Address(raw[1:-1]).compressed}]"
        except ValueError:
            return None
    host = unquote(raw).lower()
    if not host or any(char in _FORBIDDEN_HOST_CHARS or ord(char) < 0x21 for char in host):
        return None
    if not host.isascii():
        try:
            host = host.encode("idna").decode("ascii")
        except UnicodeError:
            return None
    return host


def _resolve_dots(path: str) -> str:
    segments = path.split("/")
    out: list[str] = []
    for index, segment in enumerate(segments):
        lowered = segment.lower()
        last = index == len(segments) - 1
        if lowered in (".", "%2e"):
            if last:
                out.append("")
        elif lowered in ("..", ".%2e", "%2e.", "%2e%2e"):
            if len(out) > 1:
                out.pop()
            if last:
                out.append("")
        else:
            out.append(segment)
    resolved = "/".join(out)
    return resolved if resolved.startswith("/") else "/" + resolved


def _split(raw: str) -> _Parts | None:
    text = raw.strip(_STRIP)
    for char in "\t\n\r":
        text = text.replace(char, "")
    if not text.lower().startswith("http"):
        text = f"https://{text}"
    matched = _SCHEME.match(text)
    if matched is None:
        return None
    scheme = matched.group(1).lower()
    if scheme not in DEFAULT_PORTS:
        return None
    rest = matched.group(2).lstrip("/\\")
    rest = rest.split("#", 1)[0]
    rest, question, query = rest.partition("?")
    slash = next((i for i, char in enumerate(rest) if char in "/\\"), None)
    authority, path = (rest, "") if slash is None else (rest[:slash], rest[slash:])
    userinfo, at, hostport = authority.rpartition("@")
    if not at:
        userinfo_value = None
    else:
        userinfo_value = userinfo
    if hostport.startswith("["):
        closing = hostport.find("]")
        if closing < 0:
            return None
        host_text, port_text = hostport[: closing + 1], hostport[closing + 1 :]
        if port_text and not port_text.startswith(":"):
            return None
        port_text = port_text[1:]
    else:
        host_text, _, port_text = hostport.partition(":")
    host = _normalize_host(host_text)
    if host is None:
        return None
    port: int | None = None
    if port_text:
        if not port_text.isascii() or not port_text.isdigit() or int(port_text) > 65535:
            return None
        port = int(port_text)
    return _Parts(
        scheme=scheme,
        userinfo=userinfo_value,
        host=host,
        port=None if port == DEFAULT_PORTS[scheme] else port,
        path=_percent_encode(_resolve_dots(path.replace("\\", "/")), _PATH_ENCODE),
        query=query if question else None,
    )


def normalize(raw: str) -> str | None:
    """The normalised form of a URL, or `None` for something that is not an http(s) URL."""
    parts = _split(raw)
    if parts is None:
        return None
    kept: list[tuple[str, str]] = []
    if parts.query:
        for pair in parts.query.split("&"):
            if not pair:
                continue
            name, _, value = pair.partition("=")
            key, decoded = _form_decode(name), _form_decode(value)
            lowered = key.lower()
            if lowered.startswith(TRACKING_PREFIXES) or lowered in TRACKING_KEYS:
                continue
            kept.append((key, decoded))
    query = "&".join(f"{_form_encode(key)}={_form_encode(value)}" for key, value in kept)
    out = f"{parts.scheme}://"
    if parts.userinfo is not None:
        out += f"{parts.userinfo}@"
    out += parts.host
    if parts.port is not None:
        out += f":{parts.port}"
    if parts.path == "/" and not query:
        return out
    out += parts.path
    if query:
        out += f"?{query}"
    return out


def url_hash(normalized: str) -> str:
    """The key of a normalised URL in `links` and on the bus."""
    return hashlib.sha256(normalized.encode("utf-8")).hexdigest()


def domain(normalized: str) -> str | None:
    parts = _split(normalized)
    if parts is None:
        return None
    host = parts.host.lower()
    while host.startswith("www."):
        host = host[4:]
    return host


@dataclass(frozen=True, slots=True)
class TmePublic:
    username: str
    msg_id: int


@dataclass(frozen=True, slots=True)
class TmePrivate:
    """`channel` is the marked id without its `-100` prefix."""

    channel: int
    msg_id: int


TmeMessage = TmePublic | TmePrivate


def private_chat_id(channel: int) -> int | None:
    """The marked chat id of a private link, as the archive stores chat ids."""
    value = f"-100{channel}"
    if not _I64.match(value):
        return None
    number = int(value)
    return number if I64_MIN <= number <= I64_MAX else None


def _parse_i64(text: str) -> int | None:
    if not text.isascii() or not _I64.match(text):
        return None
    number = int(text)
    return number if I64_MIN <= number <= I64_MAX else None


def tme_message(normalized: str) -> TmeMessage | None:
    """Recognises a `t.me` message link; any other `t.me` URL (a chat, an invitation, a
    sticker set) is `None` and is skipped without going to the network."""
    parts = _split(normalized)
    if parts is None or parts.host not in ("t.me", "telegram.me"):
        return None
    segments = [segment for segment in parts.path.split("/") if segment]
    match segments:
        case ["c", channel, msg] | ["c", channel, _, msg]:
            channel_id, msg_id = _parse_i64(channel), _parse_i64(msg)
            if channel_id is None or msg_id is None:
                return None
            return TmePrivate(channel=channel_id, msg_id=msg_id)
        case ["s", username, msg]:
            msg_id = _parse_i64(msg)
            return None if msg_id is None else TmePublic(username.lower(), msg_id)
        case [username, msg] | [username, _, msg] if not username.startswith("+"):
            msg_id = _parse_i64(msg)
            return None if msg_id is None else TmePublic(username.lower(), msg_id)
        case _:
            return None


def is_telegram(normalized: str) -> bool:
    return domain(normalized) in ("t.me", "telegram.me")
