"""Turning a fetched body into text: trafilatura for HTML, pypdf for PDF.

Both are CPU work on bytes someone else chose, so callers run them in a thread. Nothing here
logs: what comes out of a page is data, never a log line.
"""

import io
import re
from dataclasses import dataclass
from typing import Any, Final, cast

import trafilatura
from pypdf import PdfReader
from pypdf.errors import PyPdfError

from homedeck_linker.errors import Unsupported

PDF_PAGES: Final = 30
MIN_LANG_CHARS: Final = 80
_SCRIPT_ROOTS: Final = re.compile(
    r"""id=["'](?:root|app|__next|__nuxt|svelte)["']|data-reactroot|ng-version|__NEXT_DATA__|"""
    r"""window\.__INITIAL_STATE__|enable javascript|requires javascript""",
    re.IGNORECASE,
)
_SCRIPT_TAG: Final = re.compile(r"<script\b", re.IGNORECASE)


@dataclass(frozen=True, slots=True)
class Extracted:
    title: str | None
    text: str
    lang: str | None
    extractor: str


def _clean(value: object) -> str | None:
    if not isinstance(value, str):
        return None
    cleaned = " ".join(value.split())
    return cleaned or None


def _field(document: Any, name: str) -> object:
    if isinstance(document, dict):
        return cast("dict[str, object]", document).get(name)
    return getattr(document, name, None)


def _detect_language(text: str) -> str | None:
    if len(text) < MIN_LANG_CHARS:
        return None
    try:
        from py3langid.langid import classify  # pyright: ignore[reportUnknownVariableType]

        code, _score = cast("tuple[str, float]", classify(text[:3000]))
    except (ImportError, ValueError, OSError):
        return None
    return str(code).lower()[:8]


def extract_html(body: bytes | str, url: str, max_chars: int) -> Extracted | None:
    """The main text of a page, or `None` when trafilatura finds none."""
    document = trafilatura.bare_extraction(
        body,
        url=url,
        include_comments=False,
        include_tables=True,
        include_links=False,
        favor_precision=True,
        deduplicate=False,
        with_metadata=True,
    )
    if document is None:
        return None
    text = _field(document, "text")
    if not isinstance(text, str) or not text.strip():
        return None
    text = text.strip()[:max_chars]
    language = _clean(_field(document, "language")) or _detect_language(text)
    return Extracted(
        title=_clean(_field(document, "title")),
        text=text,
        lang=language.lower()[:8] if language else None,
        extractor="trafilatura",
    )


def looks_script_rendered(body: bytes) -> bool:
    """Whether the page is likely an empty shell that a script fills in."""
    html = body[:400_000].decode("utf-8", errors="ignore")
    return len(_SCRIPT_TAG.findall(html)) >= 3 or _SCRIPT_ROOTS.search(html) is not None


def extract_pdf(body: bytes, max_chars: int) -> Extracted:
    """The text layer of the first pages. No OCR here: a scanned PDF is `unsupported`."""
    try:
        reader = PdfReader(io.BytesIO(body))
        if reader.is_encrypted and not reader.decrypt(""):
            raise Unsupported("the PDF is encrypted")
        title = _clean(reader.metadata.title) if reader.metadata is not None else None
        chunks: list[str] = []
        total = 0
        for page in reader.pages[:PDF_PAGES]:
            piece = (page.extract_text() or "").strip()
            if piece:
                chunks.append(piece)
                total += len(piece)
            if total >= max_chars:
                break
    except PyPdfError as error:
        raise Unsupported("the PDF could not be read") from error
    except (ValueError, KeyError, TypeError, RecursionError, OSError) as error:
        raise Unsupported("the PDF could not be read") from error
    text = "\n\n".join(chunks)[:max_chars].strip()
    if not text:
        raise Unsupported("the PDF has no text layer")
    return Extracted(title=title, text=text, lang=_detect_language(text), extractor="pypdf")
