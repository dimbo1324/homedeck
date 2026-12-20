import re
from datetime import UTC, datetime, timedelta
from zoneinfo import ZoneInfo

import pytest
from hypothesis import given
from hypothesis import strategies as st

from homedeck_bot import fmt
from homedeck_bot.fmt import (
    TELEGRAM_LIMIT,
    esc,
    esc_attr,
    fmt_age,
    fmt_bytes,
    fmt_dt,
    fmt_duration,
    is_balanced,
    markdown_to_html,
    split_html,
    strip_tags,
    truncate,
)

UTC_MOMENT = datetime(2026, 12, 20, 15, 4, 5, tzinfo=UTC)


class TestEscaping:
    def test_text_and_attribute_escaping(self) -> None:
        assert esc('<b>&"x"</b>') == '&lt;b&gt;&amp;"x"&lt;/b&gt;'
        assert esc_attr('a"b<c') == "a&quot;b&lt;c"

    def test_strip_tags_unescapes(self) -> None:
        assert strip_tags("<b>a &amp; b</b> <a href='x'>c</a>") == "a & b c"


class TestNumbers:
    def test_time_carries_seconds_and_the_zone(self) -> None:
        assert fmt_dt(UTC_MOMENT, ZoneInfo("UTC")) == "20.12.2026 15:04:05 UTC"
        assert fmt_dt(UTC_MOMENT, ZoneInfo("America/Montevideo")) == "20.12.2026 12:04:05 -03"
        assert fmt_dt(None, ZoneInfo("UTC")) == "—"

    @pytest.mark.parametrize(
        ("seconds", "expected"),
        [
            (0, "0 с"),
            (59, "59 с"),
            (60, "1 мин"),
            (3700, "1 ч 1 мин"),
            (90000, "1 д 1 ч"),
            (-5, "0 с"),
        ],
    )
    def test_duration(self, seconds: int, expected: str) -> None:
        assert fmt_duration(seconds) == expected

    def test_age(self) -> None:
        assert fmt_age(UTC_MOMENT - timedelta(minutes=5), UTC_MOMENT) == "5 мин назад"
        assert fmt_age(None, UTC_MOMENT) == "—"

    @pytest.mark.parametrize(
        ("count", "expected"),
        [
            (0, "0 Б"),
            (1023, "1023 Б"),
            (1024, "1.0 КБ"),
            (1536, "1.5 КБ"),
            (5 * 1024**3, "5.0 ГБ"),
            (3 * 1024**5, "3072.0 ТБ"),
        ],
    )
    def test_bytes(self, count: int, expected: str) -> None:
        assert fmt_bytes(count) == expected

    def test_truncate(self) -> None:
        assert truncate("abc", 5) == "abc"
        assert truncate("abcdefgh", 5) == "abcd…"
        assert len(truncate("x" * 100, 10)) == 10
        assert fmt.fmt_timedelta(timedelta(seconds=61)) == "1 мин"


class TestSplitHtml:
    def test_short_text_is_one_part(self) -> None:
        assert split_html("hello\nworld") == ["hello\nworld"]

    def test_empty_text_has_no_parts(self) -> None:
        assert split_html("") == []
        assert split_html("\n\n") == []

    def test_a_long_text_splits_at_line_boundaries_within_the_limit(self) -> None:
        text = "\n".join(f"line {i} " + "x" * 90 for i in range(100))
        parts = split_html(text, limit=1000)
        assert len(parts) > 5
        assert all(len(part) <= 1000 for part in parts)
        assert "".join(p.replace("\n", "") for p in parts) == text.replace("\n", "")
        assert all(part.startswith("line ") for part in parts)

    def test_a_single_line_longer_than_the_limit_is_cut(self) -> None:
        parts = split_html("y" * 5000, limit=1000)
        assert all(len(part) <= 1000 for part in parts)
        assert "".join(parts) == "y" * 5000

    def test_the_default_limit_is_under_telegrams(self) -> None:
        parts = split_html("\n".join("z" * 100 for _ in range(200)))
        assert all(len(part) <= TELEGRAM_LIMIT for part in parts)

    def test_a_pre_block_spanning_a_cut_is_closed_and_reopened(self) -> None:
        body = "\n".join(f"log line {i} " + "q" * 40 for i in range(60))
        parts = split_html(f"<b>title</b>\n<pre>{body}</pre>", limit=800)
        assert len(parts) > 2
        for part in parts:
            assert is_balanced(part), part[:80]
            assert len(part) <= 800
        assert all(part.count("<pre>") == part.count("</pre>") for part in parts)

    @given(st.lists(st.text(alphabet="abc xyz", max_size=80), max_size=60))
    def test_property_every_part_fits_and_no_text_is_lost(self, lines: list[str]) -> None:
        text = "\n".join(lines)
        parts = split_html(text, limit=200)
        assert all(len(part) <= 200 for part in parts)
        assert re.sub(r"\s", "", "".join(parts)) == re.sub(r"\s", "", text)


class TestBalance:
    @pytest.mark.parametrize(
        ("markup", "ok"),
        [
            ("<b>a</b>", True),
            ("<b>a<i>b</i></b>", True),
            ("<b>a<i>b</b></i>", False),
            ("<b>a", False),
            ("a</b>", False),
            ("<a href='x'>y</a>", True),
            ("plain", True),
            ("<pre>x</pre><code>y</code>", True),
        ],
    )
    def test_is_balanced(self, markup: str, ok: bool) -> None:
        assert is_balanced(markup) is ok


class TestMarkdown:
    def test_inline_formatting(self) -> None:
        assert markdown_to_html("**bold** and *it* and ~~gone~~ and `code`") == (
            "<b>bold</b> and <i>it</i> and <s>gone</s> and <code>code</code>"
        )

    def test_html_in_the_input_is_escaped(self) -> None:
        out = markdown_to_html("<script>alert(1)</script> & **ok**")
        assert (
            "<script>" not in out
            and "&lt;script&gt;" in out
            and "&amp;" in out
            and "<b>ok</b>" in out
        )

    def test_headings_bullets_and_quotes(self) -> None:
        out = markdown_to_html("# Title\n- one\n* two\n> quoted")
        assert out == "<b>Title</b>\n• one\n• two\n▎quoted"

    def test_a_fenced_block_keeps_its_content_verbatim_and_escaped(self) -> None:
        out = markdown_to_html("before\n```python\nif a < b: **x**\n```\nafter")
        assert "<pre>if a &lt; b: **x**</pre>" in out
        assert "<b>" not in out

    def test_inline_code_is_not_formatted_inside(self) -> None:
        assert markdown_to_html("`**not bold**`") == "<code>**not bold**</code>"

    def test_only_trusted_links_are_clickable(self) -> None:
        text = "[good](https://t.me/pub/5) and [evil](https://phish.example/login)"
        out = markdown_to_html(text, trusted_urls=frozenset({"https://t.me/pub/5"}))
        assert '<a href="https://t.me/pub/5">good</a>' in out
        assert "phish.example/login" not in out
        assert "evil (phish.example)" in out

    def test_verified_citations_become_links_and_unknown_markers_stay_text(self) -> None:
        out = markdown_to_html("a [1] b [2] c [7]", citation_links={1: "https://t.me/pub/5"})
        assert '<a href="https://t.me/pub/5">[1]</a>' in out
        assert "[2]" in out and "[7]" in out and out.count("<a ") == 1

    def test_a_citation_url_with_quotes_cannot_break_the_attribute(self) -> None:
        out = markdown_to_html("[1]", citation_links={1: 'https://x/"onmouseover="y'})
        assert 'href="https://x/&quot;onmouseover=&quot;y"' in out

    def test_misnested_markup_falls_back_to_plain_escaped_text(self) -> None:
        source = "**a _b** c_ <tag>"
        out = markdown_to_html(source)
        assert out == esc(source)

    def test_a_nul_byte_cannot_spoof_a_placeholder(self) -> None:
        assert "\x00" not in markdown_to_html("a\x000\x00b `c`")

    def test_snake_case_words_are_not_italicised(self) -> None:
        assert markdown_to_html("use snake_case_name here") == "use snake_case_name here"

    @given(st.text(max_size=200))
    def test_property_the_result_is_always_well_formed(self, text: str) -> None:
        assert is_balanced(markdown_to_html(text))
