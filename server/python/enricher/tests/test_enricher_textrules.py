import pytest
from hypothesis import given
from hypothesis import strategies as st

from homedeck_enricher import textrules
from homedeck_enricher.textrules import clip, normalise, text_sha256, worth_embedding


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("спасибо", False),
        ("", False),
        ("   \n  ", False),
        ("https://example.com/a-very-long-link-with-many-characters", False),
        ("www.example.com/some/long/path/with/many/characters here", False),
        ("t.me/channel/12345 and more", False),
        ("t.me/channel/12345 and more linked words", True),
        ("123456789012345", True),
        ("12345678901234", False),
        ("открытие счёта в банке", True),
        ("это очень короткий!!!", True),
        ("а б в г д е ж з и к л м н о", False),
        ("а б в г д е ж з и к л м н о п", True),
        ("https://a.example/x открытие счёта нерезидентам", True),
        ("!!!!!!!!!!!!!!!!!!!!!!!!!!!!", False),
    ],
)
def test_worth_embedding_follows_the_knowledge_core_rule(text: str, expected: bool) -> None:
    assert worth_embedding(text) is expected


def test_the_threshold_is_fifteen_meaningful_characters() -> None:
    assert textrules.MIN_MEANINGFUL_CHARS == 15


def test_normalisation_folds_case_yo_and_whitespace() -> None:
    assert normalise("  Ёлка\n\tБОЛЬШАЯ  ") == "елка большая"


def test_the_hash_ignores_case_and_spacing_but_not_words() -> None:
    assert text_sha256("Привет  Мир") == text_sha256("привет мир")
    assert text_sha256("привет мир") != text_sha256("привет миру")
    assert len(text_sha256("x")) == 64


@given(st.text(alphabet="абвгдёжзйклmnopQRSTUVXYZ 0123\n\t", max_size=200))
def test_normalisation_is_idempotent(text: str) -> None:
    assert normalise(normalise(text)) == normalise(text)


def test_clipping_keeps_short_texts_and_cuts_long_ones() -> None:
    assert clip("abc") == "abc"
    assert len(clip("x" * 5000)) == textrules.MAX_EMBED_CHARS
    assert clip("abcdef", 3) == "abc"
