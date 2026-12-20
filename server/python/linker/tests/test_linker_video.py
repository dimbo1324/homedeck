# pyright: reportPrivateUsage=false
import asyncio
import time
from collections.abc import Callable
from types import SimpleNamespace
from typing import Any

import httpx
import pytest
from yt_dlp.utils import DownloadError

from homedeck_linker import video
from homedeck_linker.errors import Blocked, PermanentError, TransientError, Unsupported
from homedeck_linker.fetcher import RawResponse

VTT = """WEBVTT
Kind: captions
Language: es

00:00:01.000 --> 00:00:03.000 align:start position:0%
Hola a <c.colorE5E5E5>todos</c>

00:00:03.000 --> 00:00:05.000
Hola a todos

00:00:05.000 --> 00:00:07.000
hoy hablamos de cuentas
"""


def tracks(*pairs: tuple[str, str]) -> list[dict[str, str]]:
    return [{"ext": ext, "url": url} for ext, url in pairs]


@pytest.mark.parametrize(
    "host",
    [
        "youtube.com",
        "WWW.YOUTUBE.COM",
        "m.youtube.com",
        "youtu.be",
        "vimeo.com",
        "rutube.ru",
        "dailymotion.com",
    ],
)
def test_video_hosts_are_recognised(host: str) -> None:
    assert video.is_video_url(host)


@pytest.mark.parametrize(
    "host", ["example.org", "youtube.com.evil.example", "notyoutube.com", "", "t.me"]
)
def test_other_hosts_are_not(host: str) -> None:
    assert not video.is_video_url(host)


def test_the_extractor_never_downloads_and_is_held_to_a_short_list() -> None:
    options = video._options(15)
    assert options["skip_download"] is True
    assert options["noplaylist"] is True
    assert options["writesubtitles"] is False
    assert options["writeautomaticsub"] is False
    assert options["socket_timeout"] == 15
    assert set(options["allowed_extractors"]) == set(video.EXTRACTORS)
    assert options["cachedir"] is False
    assert not {"format", "outtmpl", "paths", "postprocessors"} & set(options)


def test_the_extractors_logger_swallows_everything() -> None:
    silent = video._Silent()
    for method in (silent.debug, silent.info, silent.warning, silent.error):
        assert method("https://x.example/?secret=1") is None


def test_written_subtitles_beat_automatic_ones_and_languages_follow_the_order() -> None:
    info = {
        "subtitles": {"en": tracks(("vtt", "u-en")), "es": tracks(("vtt", "u-es"))},
        "automatic_captions": {"ru": tracks(("vtt", "u-ru-auto"))},
    }
    code, chosen = video._pick_tracks(info) or ("", [])
    assert (code, chosen[0]["url"]) == ("es", "u-es")


def test_russian_comes_first_then_spanish_then_english() -> None:
    info = {
        "subtitles": {
            "en": tracks(("vtt", "e")),
            "es": tracks(("vtt", "s")),
            "ru": tracks(("vtt", "r")),
        }
    }
    assert (video._pick_tracks(info) or ("",))[0] == "ru"
    del info["subtitles"]["ru"]
    assert (video._pick_tracks(info) or ("",))[0] == "es"


def test_automatic_captions_are_used_when_nothing_is_written() -> None:
    info = {"subtitles": {}, "automatic_captions": {"en": tracks(("vtt", "auto"))}}
    assert video._pick_tracks(info) == ("en", tracks(("vtt", "auto")))


def test_a_regional_code_counts_as_its_language() -> None:
    info = {"subtitles": {"es-419": tracks(("vtt", "latam"))}}
    assert (video._pick_tracks(info) or ("",))[0] == "es-419"


@pytest.mark.parametrize(
    "info",
    [
        {},
        {"subtitles": {"fr": tracks(("vtt", "x"))}},
        {"subtitles": "nope"},
        {"subtitles": {"es": []}},
        {"automatic_captions": None},
    ],
)
def test_no_usable_subtitles_gives_nothing(info: dict[str, Any]) -> None:
    assert video._pick_tracks(info) is None


def test_webvtt_is_preferred_to_json3_and_unknown_formats_are_skipped() -> None:
    assert video._choose_url(tracks(("json3", "j"), ("vtt", "v"))) == "v"
    assert video._choose_url(tracks(("json3", "j"))) == "j"
    assert video._choose_url(tracks(("ttml", "t"), ("srv3", "s"))) is None
    assert video._choose_url([]) is None


def test_webvtt_becomes_plain_text_without_timings_tags_or_repeats() -> None:
    assert video._vtt_to_text(VTT) == "Hola a todos hoy hablamos de cuentas"


def test_json3_becomes_plain_text() -> None:
    raw = (
        '{"events": [{"segs": [{"utf8": "Hola "}, {"utf8": "mundo"}]}, {"tStartMs": 5}, '
        '{"segs": [{"utf8": "\\n"}]}, {"segs": [{"utf8": "adiós"}]}]}'
    )
    assert video._json3_to_text(raw) == "Hola mundo adiós"
    assert video._json3_to_text("not json") == ""
    assert video._json3_to_text("[]") == ""


@pytest.mark.parametrize(
    ("seconds", "text"), [(59, "0:59"), (61, "1:01"), (3600, "1:00:00"), (3725.9, "1:02:05")]
)
def test_durations_read_as_clock_time(seconds: float, text: str) -> None:
    assert video._duration(seconds) == text


@pytest.mark.parametrize("seconds", [0, -5, None, "9"])
def test_a_missing_or_nonsense_duration_is_left_out(seconds: object) -> None:
    assert video._duration(seconds) is None


class FakeFetcher:
    def __init__(self, response: Any = None) -> None:
        self.config = SimpleNamespace(timeout_s=5)
        self.response = response
        self.calls: list[tuple[str, dict[str, Any]]] = []

    async def get_following(self, url: str, **kwargs: Any) -> RawResponse:
        self.calls.append((url, kwargs))
        if isinstance(self.response, Exception):
            raise self.response
        return self.response


@pytest.fixture(autouse=True)
def public(monkeypatch: pytest.MonkeyPatch) -> list[tuple[str, int]]:
    asked: list[tuple[str, int]] = []

    async def resolve(host: str, port: int) -> list[Any]:
        asked.append((host, port))
        return []

    monkeypatch.setattr(video, "resolve_public", resolve)
    return asked


def info() -> dict[str, Any]:
    return {
        "title": "Cuentas en Uruguay",
        "uploader": "Canal Uno",
        "duration": 754,
        "description": "Una guía.",
        "subtitles": {"es": tracks(("vtt", "https://subs.example/es.vtt"))},
    }


def extracting(result: dict[str, Any]) -> Callable[[str, int], dict[str, Any]]:
    def extract_info(_url: str, _timeout: int) -> dict[str, Any]:
        return result

    return extract_info


async def test_a_video_is_read_into_header_description_and_subtitles(
    monkeypatch: pytest.MonkeyPatch, public: list[tuple[str, int]]
) -> None:
    monkeypatch.setattr(video, "_extract_info", extracting(info()))
    fetcher = FakeFetcher(
        RawResponse(200, httpx.Headers({}), VTT.encode(), "https://subs.example/es.vtt")
    )
    clip = await video.read_video("https://youtu.be/abc", "youtu.be", 443, fetcher, 10_000)  # pyright: ignore[reportArgumentType]
    assert clip.title == "Cuentas en Uruguay"
    assert clip.lang == "es"
    assert clip.text.startswith("Channel: Canal Uno\nDuration: 12:34")
    assert "Una guía." in clip.text
    assert "Subtitles:\nHola a todos hoy hablamos de cuentas" in clip.text
    assert public == [("youtu.be", 443)], "the page host is vetted before the extractor sees it"
    assert fetcher.calls[0][0] == "https://subs.example/es.vtt", (
        "the subtitles go through the guarded fetcher"
    )
    assert fetcher.calls[0][1]["max_bytes"] == video.SUBTITLE_MAX_BYTES


async def test_the_text_is_cut_at_the_limit(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(video, "_extract_info", extracting({**info(), "description": "x" * 5000}))
    fetcher = FakeFetcher(RawResponse(200, httpx.Headers({}), b"", "u"))
    clip = await video.read_video("https://youtu.be/abc", "youtu.be", 443, fetcher, 300)  # pyright: ignore[reportArgumentType]
    assert len(clip.text) <= 300


@pytest.mark.parametrize(
    "response",
    [
        PermanentError("gone"),
        TransientError("down"),
        Blocked("private"),
        RawResponse(404, httpx.Headers({}), b"", "u"),
    ],
)
async def test_a_subtitle_file_that_cannot_be_read_does_not_lose_the_metadata(
    monkeypatch: pytest.MonkeyPatch, response: Any
) -> None:
    monkeypatch.setattr(video, "_extract_info", extracting(info()))
    fetcher = FakeFetcher(response)
    clip = await video.read_video("https://youtu.be/abc", "youtu.be", 443, fetcher, 10_000)  # pyright: ignore[reportArgumentType]
    assert "Una guía." in clip.text
    assert "Subtitles:" not in clip.text


async def test_a_video_without_subtitles_has_only_its_metadata(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(
        video,
        "_extract_info",
        extracting({"title": "T", "description": "D", "language": "EN"}),
    )
    clip = await video.read_video("https://youtu.be/abc", "youtu.be", 443, FakeFetcher(), 1000)  # pyright: ignore[reportArgumentType]
    assert (clip.title, clip.text, clip.lang) == ("T", "D", "en")


async def test_json3_subtitles_are_understood(monkeypatch: pytest.MonkeyPatch) -> None:
    data = {**info(), "subtitles": {"ru": tracks(("json3", "https://subs.example/ru.json"))}}
    monkeypatch.setattr(video, "_extract_info", extracting(data))
    body = b'{"events": [{"segs": [{"utf8": "privet"}]}]}'
    fetcher = FakeFetcher(RawResponse(200, httpx.Headers({}), body, "u"))
    clip = await video.read_video("https://youtu.be/abc", "youtu.be", 443, fetcher, 1000)  # pyright: ignore[reportArgumentType]
    assert clip.lang == "ru"
    assert "privet" in clip.text


@pytest.mark.parametrize(
    ("message", "expected"),
    [
        ("ERROR: [youtube] abc: Video unavailable", PermanentError),
        ("ERROR: Private video. Sign in", PermanentError),
        ("This video has been removed", PermanentError),
        ("ERROR: Unsupported URL: https://x", Unsupported),
        ("ERROR: no suitable extractor", Unsupported),
        ("ERROR: Unable to download webpage: timed out", TransientError),
    ],
)
async def test_extractor_failures_are_classified(
    monkeypatch: pytest.MonkeyPatch, message: str, expected: type[Exception]
) -> None:
    def fail(url: str, timeout: int) -> dict[str, Any]:
        raise DownloadError(message)

    monkeypatch.setattr(video, "_extract_info", fail)
    with pytest.raises(expected) as caught:
        await video.read_video("https://youtu.be/abc", "youtu.be", 443, FakeFetcher(), 1000)  # pyright: ignore[reportArgumentType]
    assert "youtu.be/abc" not in str(caught.value)


async def test_a_slow_extractor_is_transient(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(video, "EXTRACT_TIMEOUT_S", 0.05)

    def slow(url: str, timeout: int) -> dict[str, Any]:
        time.sleep(0.4)
        return info()

    monkeypatch.setattr(video, "_extract_info", slow)
    with pytest.raises(TransientError):
        await video.read_video("https://youtu.be/abc", "youtu.be", 443, FakeFetcher(), 1000)  # pyright: ignore[reportArgumentType]
    await asyncio.sleep(0.5)


async def test_a_video_with_nothing_readable_is_unsupported(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(video, "_extract_info", extracting({}))
    with pytest.raises(Unsupported):
        await video.read_video("https://youtu.be/abc", "youtu.be", 443, FakeFetcher(), 1000)  # pyright: ignore[reportArgumentType]


async def test_a_page_host_that_is_not_public_is_never_given_to_the_extractor(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    async def refuse(host: str, port: int) -> list[Any]:
        raise Blocked("private")

    called: list[str] = []

    def spy(url: str, _timeout: int) -> dict[str, Any]:
        called.append(url)
        return info()

    monkeypatch.setattr(video, "resolve_public", refuse)
    monkeypatch.setattr(video, "_extract_info", spy)
    with pytest.raises(Blocked):
        await video.read_video("https://youtu.be/abc", "youtu.be", 443, FakeFetcher(), 1000)  # pyright: ignore[reportArgumentType]
    assert called == []
