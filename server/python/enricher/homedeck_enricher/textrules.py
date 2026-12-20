"""What deserves an embedding, and the key a text is cached under. Mirrors
`knowledge-core/src/text.rs` (`worth_embedding`)."""

import hashlib
import re
import unicodedata
from typing import Final

from homedeck_common.urls import looks_like_url

MIN_MEANINGFUL_CHARS: Final = 15
MAX_EMBED_CHARS: Final = 4000

_SPACES = re.compile(r"\s+")


def worth_embedding(text: str) -> bool:
    """At least 15 characters of something other than links and whitespace (level 1)."""
    meaningful = 0
    for word in text.split():
        if looks_like_url(word):
            continue
        meaningful += sum(1 for char in word if char.isalnum())
        if meaningful >= MIN_MEANINGFUL_CHARS:
            return True
    return False


def normalise(text: str) -> str:
    """NFKC, case-folded, `ё` as `е`, whitespace collapsed. Only this service reads the cache
    it keys, so the form need only be stable."""
    folded = unicodedata.normalize("NFKC", text).casefold().replace("ё", "е")
    return _SPACES.sub(" ", folded).strip()


def text_sha256(text: str) -> str:
    return hashlib.sha256(normalise(text).encode("utf-8")).hexdigest()


def clip(text: str, max_chars: int = MAX_EMBED_CHARS) -> str:
    return text if len(text) <= max_chars else text[:max_chars]
