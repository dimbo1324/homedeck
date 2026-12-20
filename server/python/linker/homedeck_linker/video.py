"""YouTube and similar (spec F-LN-4): the title, description, channel, duration and the
subtitles (automatic ones too), read by yt-dlp in this process.

Nothing is downloaded: no video, no audio. `linker.youtube_audio` only records the owner's
wish for a transcription path that this service does not implement; the audio would be the
transcriber's to take. yt-dlp is held to a short list of hosts and extractors, and the subtitle
files are fetched by the guarded fetcher, not by yt-dlp.
"""

import asyncio
import json
import re
from dataclasses import dataclass
from typing import Any, Final

import yt_dlp

from homedeck_linker.errors import FetchProblem, PermanentError, TransientError, Unsupported
from homedeck_linker.fetcher import SafeFetcher
from homedeck_linker.guard import resolve_public

VIDEO_HOSTS: Final = frozenset(
    {
        "youtube.com",
        "www.youtube.com",
        "m.youtube.com",
        "music.youtube.com",
        "youtu.be",
        "vimeo.com",
        "www.vimeo.com",
        "player.vimeo.com",
        "dailymotion.com",
        "www.dailymotion.com",
        "rutube.ru",
        "www.rutube.ru",
    }
)
EXTRACTORS: Final = (r"youtube.*", r"vimeo.*", r"dailymotion.*", r"rutube.*")
PREFERRED_LANGUAGES: Final = ("ru", "es", "en")
EXTRACT_TIMEOUT_S: Final = 60.0
SUBTITLE_MAX_BYTES: Final = 2 * 1024 * 1024
SUBTITLE_FORMATS: Final = ("vtt", "json3")
_VTT_TAG = re.compile(r"<[^>]+>")
_VTT_TIMING = re.compile(r"^\d{1,2}:\d{2}(?::\d{2})?[.,]\d{3}\s+-->")


class _Silent:
    """yt-dlp's logger: it would print URLs, which must not reach a log."""

    def debug(self, msg: str) -> None: ...
    def info(self, msg: str) -> None: ...
    def warning(self, msg: str) -> None: ...
    def error(self, msg: str) -> None: ...


@dataclass(frozen=True, slots=True)
class VideoText:
    title: str | None
    text: str
    lang: str | None


def is_video_url(host: str) -> bool:
    return host.lower() in VIDEO_HOSTS


def _options(timeout_s: int) -> dict[str, Any]:
    return {
        "quiet": True,
        "no_warnings": True,
        "noprogress": True,
        "logger": _Silent(),
        "skip_download": True,
        "noplaylist": True,
        "playlist_items": "1",
        "socket_timeout": timeout_s,
        "retries": 1,
        "cachedir": False,
        "allowed_extractors": list(EXTRACTORS),
        "extract_flat": False,
        "ignoreerrors": False,
        "writesubtitles": False,
        "writeautomaticsub": False,
    }


def _extract_info(url: str, timeout_s: int) -> dict[str, Any]:
    with yt_dlp.YoutubeDL(_options(timeout_s)) as downloader:
        info = downloader.extract_info(url, download=False)
    if not isinstance(info, dict):
        raise PermanentError("the video extractor returned nothing")
    return info


def _pick_tracks(info: dict[str, Any]) -> tuple[str, list[dict[str, Any]]] | None:
    """The subtitle track list of the best language: written subtitles before automatic ones,
    ru, es, en in that order, then any."""
    for field in ("subtitles", "automatic_captions"):
        available = info.get(field)
        if not isinstance(available, dict) or not available:
            continue
        for wanted in PREFERRED_LANGUAGES:
            for code, tracks in available.items():
                if (
                    str(code).lower().split("-")[0] == wanted
                    and isinstance(tracks, list)
                    and tracks
                ):
                    return str(code), tracks
    return None


def _choose_url(tracks: list[dict[str, Any]]) -> str | None:
    for extension in SUBTITLE_FORMATS:
        for track in tracks:
            url = track.get("url")
            if track.get("ext") == extension and isinstance(url, str):
                return url
    return None


def _vtt_to_text(raw: str) -> str:
    lines: list[str] = []
    for line in raw.splitlines():
        stripped = line.strip()
        if (
            not stripped
            or stripped == "WEBVTT"
            or stripped.startswith(("Kind:", "Language:", "NOTE", "STYLE"))
            or _VTT_TIMING.match(stripped)
            or stripped.isdigit()
        ):
            continue
        cleaned = _VTT_TAG.sub("", stripped).strip()
        if cleaned and (not lines or lines[-1] != cleaned):
            lines.append(cleaned)
    return " ".join(lines)


def _json3_to_text(raw: str) -> str:
    try:
        document = json.loads(raw)
    except ValueError:
        return ""
    pieces: list[str] = []
    for event in document.get("events", []) if isinstance(document, dict) else []:
        segments = event.get("segs") if isinstance(event, dict) else None
        if isinstance(segments, list):
            line = "".join(str(seg.get("utf8", "")) for seg in segments if isinstance(seg, dict))
            line = line.replace("\n", " ").strip()
            if line:
                pieces.append(line)
    return " ".join(pieces)


def _duration(seconds: object) -> str | None:
    if not isinstance(seconds, int | float) or seconds <= 0:
        return None
    total = int(seconds)
    hours, rest = divmod(total, 3600)
    minutes, secs = divmod(rest, 60)
    return f"{hours}:{minutes:02d}:{secs:02d}" if hours else f"{minutes}:{secs:02d}"


async def read_video(
    url: str, host: str, port: int, fetcher: SafeFetcher, max_chars: int
) -> VideoText:
    # The page address is vetted like any other before yt-dlp is allowed to look at it.
    await resolve_public(host, port)
    timeout_s = fetcher.config.timeout_s
    try:
        async with asyncio.timeout(EXTRACT_TIMEOUT_S):
            info = await asyncio.to_thread(_extract_info, url, timeout_s)
    except TimeoutError as error:
        raise TransientError("the video extractor took too long") from error
    except yt_dlp.utils.DownloadError as error:
        message = str(error).lower()
        if any(word in message for word in ("unavailable", "private", "removed", "not available")):
            raise PermanentError("the video is unavailable") from error
        if any(word in message for word in ("unsupported url", "no suitable")):
            raise Unsupported("the video host is not supported") from error
        raise TransientError("the video extractor failed") from error

    title = info.get("title") if isinstance(info.get("title"), str) else None
    header = [
        f"Channel: {info['uploader']}" if isinstance(info.get("uploader"), str) else None,
        f"Duration: {_duration(info.get('duration'))}" if _duration(info.get("duration")) else None,
    ]
    description = info.get("description") if isinstance(info.get("description"), str) else ""
    picked = _pick_tracks(info)
    subtitles, lang = "", None
    if picked is not None:
        code, tracks = picked
        lang = code.lower().split("-")[0]
        subtitles = await _read_subtitles(tracks, fetcher)
    if lang is None and isinstance(info.get("language"), str):
        lang = str(info["language"]).lower()[:8]

    sections = ["\n".join(line for line in header if line), description.strip()]
    if subtitles:
        sections.append(f"Subtitles:\n{subtitles}")
    text = "\n\n".join(section for section in sections if section)[:max_chars].strip()
    if not text and title is None:
        raise Unsupported("the video has no readable metadata")
    return VideoText(title=title.strip() if title else None, text=text, lang=lang)


async def _read_subtitles(tracks: list[dict[str, Any]], fetcher: SafeFetcher) -> str:
    url = _choose_url(tracks)
    if url is None:
        return ""
    try:
        response = await fetcher.get_following(url, max_redirects=3, max_bytes=SUBTITLE_MAX_BYTES)
    except FetchProblem:
        return ""
    if response.status != 200:
        return ""
    raw = response.body.decode("utf-8", errors="replace")
    return _json3_to_text(raw) if raw.lstrip().startswith("{") else _vtt_to_text(raw)
