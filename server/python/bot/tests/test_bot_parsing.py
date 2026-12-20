import pytest

from homedeck_bot import parsing


class TestSplitSearch:
    @pytest.mark.parametrize(
        ("text", "query", "period"),
        [
            ("комиссии банка | за неделю", "комиссии банка", "за неделю"),
            ("fees | last 3 days", "fees", "last 3 days"),
            ("комиссии банка за неделю", "комиссии банка", "за неделю"),
            ("fees last month", "fees", "last month"),
            ("fees yesterday", "fees", "yesterday"),
            ("fees сегодня", "fees", "сегодня"),
            ("fees past 2 weeks", "fees", "past 2 weeks"),
            ("fees", "fees", None),
            ("cedula appointment", "cedula appointment", None),
            ("  spaced   ", "spaced", None),
        ],
    )
    def test_cases(self, text: str, query: str, period: str | None) -> None:
        assert parsing.split_search(text) == (query, period)

    def test_a_bare_period_word_is_a_query_not_a_period(self) -> None:
        assert parsing.split_search("week") == ("week", None)

    def test_an_empty_period_after_the_bar_is_not_a_period(self) -> None:
        assert parsing.split_search("fees |") == ("fees |", None)

    def test_an_empty_query_before_the_bar_falls_back_to_the_trailing_period(self) -> None:
        assert parsing.split_search("| week") == ("|", "week")


class TestDigestArgs:
    @pytest.mark.parametrize(
        ("text", "period", "target"),
        [
            ("", None, None),
            ("week", "week", None),
            ("last 3 days @my_channel", "last 3 days", "@my_channel"),
            ("@my_channel", None, "@my_channel"),
            ("прошлая неделя -1001234567", "прошлая неделя", "-1001234567"),
            ("week @ab", "week @ab", None),
        ],
    )
    def test_cases(self, text: str, period: str | None, target: str | None) -> None:
        assert parsing.split_digest_args(text) == (period, target)

    @pytest.mark.parametrize(
        ("token", "ok"),
        [
            ("@my_channel", True),
            ("-100123456", True),
            ("@ab", False),
            ("channel", False),
            ("-12", False),
        ],
    )
    def test_is_channel(self, token: str, ok: bool) -> None:
        assert parsing.is_channel(token) is ok


class TestReferences:
    @pytest.mark.parametrize(
        ("text", "ok"),
        [
            ("@uy_bancos", True),
            ("https://t.me/uy_bancos", True),
            ("t.me/uy_bancos", True),
            ("https://telegram.me/x", True),
            ("https://t.me/+AbCdEf123", True),
            ("-1001234567890", True),
            ("12345", True),
            ("@ab", False),
            ("hello", False),
            ("https://example.com/x", False),
            ("", False),
        ],
    )
    def test_is_reference(self, text: str, ok: bool) -> None:
        assert parsing.is_reference(text) is ok

    @pytest.mark.parametrize(
        ("text", "invitation"),
        [
            ("https://t.me/+AbCd", True),
            ("t.me/joinchat/AbCd", True),
            ("https://t.me/public", False),
            ("@x_chat", False),
        ],
    )
    def test_is_invitation(self, text: str, invitation: bool) -> None:
        assert parsing.is_invitation(text) is invitation


class TestLogin:
    @pytest.mark.parametrize(
        ("text", "expected"),
        [
            ("+598 99 123 456", "+59899123456"),
            ("59899123456", "59899123456"),
            ("(598) 99-123-456", "59899123456"),
            ("+1234", None),
            ("phone", None),
            ("+5989912345678901234", None),
        ],
    )
    def test_phone(self, text: str, expected: str | None) -> None:
        assert parsing.normalize_phone(text) == expected

    @pytest.mark.parametrize(
        ("text", "separated"),
        [
            ("1 2 3 4 5", True),
            ("1-2-3-4-5", True),
            ("1.2.3.4.5.6", True),
            ("1  2   3 4 5", True),
            ("12345", False),
            ("1 2 3", False),
            ("1 2 3 4 5 6 7 8 9", False),
            ("12 34 5", False),
            ("a b c d e", False),
        ],
    )
    def test_code_separators(self, text: str, separated: bool) -> None:
        assert parsing.has_code_separators(text) is separated

    @pytest.mark.parametrize(
        ("text", "bare"),
        [
            ("12345", True),
            ("123456", True),
            (" 12345 ", True),
            ("1234", False),
            ("1 2 3 4 5", False),
        ],
    )
    def test_bare_code(self, text: str, bare: bool) -> None:
        assert parsing.looks_like_bare_code(text) is bare


class TestMisc:
    @pytest.mark.parametrize(
        ("text", "expected"),
        [
            ("bot", "bot"),
            ("Control-API", "control-api"),
            ("a", None),
            ("1bot", None),
            ("bot; rm", None),
            ("", None),
        ],
    )
    def test_service(self, text: str, expected: str | None) -> None:
        assert parsing.normalize_service(text) == expected

    @pytest.mark.parametrize(
        ("text", "value"), [("5", 5), ("500", 200), ("0", 1), ("-3", 1), ("x", 30), ("", 30)]
    )
    def test_count(self, text: str, value: int) -> None:
        assert parsing.parse_count(text, 30, 1, 200) == value

    @pytest.mark.parametrize(
        ("text", "tags"),
        [
            ("banks, Docs ,#rent", ["banks", "docs", "rent"]),
            ("a\nb;c", ["a", "b", "c"]),
            ("-", []),
            ("", []),
            ("a, a, A", ["a"]),
            ("x" * 41, []),
        ],
    )
    def test_tags(self, text: str, tags: list[str]) -> None:
        assert parsing.parse_tags(text) == tags

    def test_hot_periods(self) -> None:
        assert parsing.HOT_PERIODS == {
            "day": "last day",
            "week": "last week",
            "month": "last month",
        }
