import json
from pathlib import Path
from typing import Any

import pytest
from hypothesis import given
from hypothesis import strategies as st

from homedeck_common import urls
from homedeck_common.urls import TmePrivate, TmePublic

FIXTURE: dict[str, Any] = json.loads(
    (Path(__file__).resolve().parents[3] / "contracts" / "fixtures" / "urls.json").read_text(
        "utf-8"
    )
)


class TestGoldenTable:
    @pytest.mark.parametrize("case", FIXTURE["normalize"], ids=lambda c: c["input"][:50] or "empty")
    def test_normalize(self, case: dict[str, Any]) -> None:
        assert urls.normalize(case["input"]) == case["output"]

    @pytest.mark.parametrize("case", FIXTURE["extract"], ids=lambda c: c["text"][:40])
    def test_extract(self, case: dict[str, Any]) -> None:
        assert urls.extract(case["text"]) == case["urls"]

    @pytest.mark.parametrize("case", FIXTURE["domain"], ids=lambda c: c["input"])
    def test_domain(self, case: dict[str, Any]) -> None:
        assert urls.domain(case["input"]) == case["output"]

    @pytest.mark.parametrize("case", FIXTURE["tme_message"], ids=lambda c: c["input"])
    def test_tme_message(self, case: dict[str, Any]) -> None:
        expect = case["expect"]
        parsed = urls.tme_message(case["input"])
        if expect is None:
            assert parsed is None
        elif expect["kind"] == "public":
            assert parsed == TmePublic(expect["username"], expect["msg_id"])
        else:
            assert parsed == TmePrivate(expect["channel"], expect["msg_id"])

    @pytest.mark.parametrize("case", FIXTURE["private_chat_id"], ids=lambda c: str(c["channel"]))
    def test_private_chat_id(self, case: dict[str, Any]) -> None:
        assert urls.private_chat_id(case["channel"]) == case["chat_id"]

    @pytest.mark.parametrize("case", FIXTURE["url_hash"], ids=lambda c: c["input"])
    def test_url_hash(self, case: dict[str, Any]) -> None:
        assert urls.url_hash(case["input"]) == case["sha256"]


class TestNormalize:
    def test_tracking_parameters_are_removed_and_the_rest_kept_in_order(self) -> None:
        raw = "https://e.com/p?z=1&utm_source=a&fbclid=b&y=2&gclid=c"
        assert urls.normalize(raw) == "https://e.com/p?z=1&y=2"

    def test_the_fragment_goes(self) -> None:
        assert "#" not in (urls.normalize("https://e.com/a#b?c") or "#")

    def test_leading_and_trailing_whitespace_and_inner_newlines_are_ignored(self) -> None:
        assert urls.normalize("  https://e.com/a\n ") == "https://e.com/a"
        assert urls.normalize("https://e.com/a\tb") == "https://e.com/ab"

    def test_backslashes_are_slashes_in_the_path(self) -> None:
        assert urls.normalize("https://e.com\\a\\b") == "https://e.com/a/b"

    def test_ipv6_hosts_are_kept_in_brackets(self) -> None:
        assert urls.normalize("http://[::1]:8080/x") == "http://[::1]:8080/x"
        assert urls.normalize("http://[zz]/x") is None

    @pytest.mark.parametrize("raw", ["https://e.com:99999/", "https://e.com:abc/", "http://[::1/x"])
    def test_bad_ports_and_brackets_fail(self, raw: str) -> None:
        assert urls.normalize(raw) is None

    def test_userinfo_is_preserved(self) -> None:
        assert urls.normalize("https://u@e.com/x") == "https://u@e.com/x"

    @given(
        host=st.from_regex(r"[a-z][a-z0-9]{0,8}\.(com|org|uy)", fullmatch=True),
        path=st.text(alphabet="abcXYZ09 /._-%é", max_size=20),
        query=st.text(alphabet="abc=&+%~ é09_", max_size=20),
    )
    def test_property_normalising_twice_changes_nothing(
        self, host: str, path: str, query: str
    ) -> None:
        once = urls.normalize(f"https://{host}/{path}?{query}")
        assert once is not None
        assert urls.normalize(once) == once

    @given(
        host=st.from_regex(r"[a-z]{1,8}\.com", fullmatch=True),
        keys=st.lists(st.sampled_from(["utm_a", "UTM_B", "fbclid", "gclid", "si"]), max_size=4),
    )
    def test_property_no_tracking_key_survives(self, host: str, keys: list[str]) -> None:
        query = "&".join(f"{key}=1" for key in keys) + "&keep=1"
        assert urls.normalize(f"https://{host}/?{query}") == f"https://{host}/?keep=1"


class TestHelpers:
    @pytest.mark.parametrize(
        ("token", "expected"),
        [
            ("http://a", True),
            ("HTTPS://a", True),
            ("www.a.com", True),
            ("t.me/x", True),
            ("ftp://a", False),
            ("a.com", False),
        ],
    )
    def test_looks_like_url(self, token: str, expected: bool) -> None:
        assert urls.looks_like_url(token) is expected

    def test_is_telegram(self) -> None:
        assert urls.is_telegram("https://t.me/x/1")
        assert urls.is_telegram("https://telegram.me/x")
        assert not urls.is_telegram("https://example.com")

    def test_private_chat_id_outside_i64_is_none(self) -> None:
        assert urls.private_chat_id(10**30) is None

    def test_extract_keeps_order_and_duplicates(self) -> None:
        text = "https://a.com/1 https://a.com/1 www.b.com"
        assert urls.extract(text) == ["https://a.com/1", "https://a.com/1", "www.b.com"]

    def test_hash_is_hex_sha256(self) -> None:
        digest = urls.url_hash("https://example.com")
        assert len(digest) == 64
        assert int(digest, 16) >= 0
        assert digest == urls.url_hash("https://example.com")
