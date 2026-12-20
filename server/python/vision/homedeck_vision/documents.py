"""Text from documents (spec F-VI-4): the text layer of a PDF (pypdf), DOCX through
python-docx, and Docling for a PDF with no text layer when it is installed. At most the first
`max_pages` pages. PyMuPDF is not used: its licence is AGPL.

Blocking: callers run it with `asyncio.to_thread`.
"""

import importlib
import zipfile
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from pypdf import PdfReader
from pypdf.errors import PyPdfError

from homedeck_vision.config import VisionConfig

#: A PDF whose text layer is shorter than this (all pages together) is treated as a scan.
MIN_TEXT_LAYER_CHARS = 40
#: A DOCX has no pages; this many characters stand for a page when the limit is applied.
CHARS_PER_PAGE = 3000


class UnsupportedDocumentError(Exception):
    """A kind of file that is not read (the status becomes `skipped`)."""


class UnreadableDocumentError(Exception):
    """A file of a supported kind that cannot be read (the status becomes `failed`)."""


@dataclass(frozen=True, slots=True)
class DocumentText:
    text: str
    pages: int
    model: str


def _kind(path: Path) -> str:
    with path.open("rb") as handle:
        head = handle.read(8)
    if head.startswith(b"%PDF"):
        return "pdf"
    if head.startswith(b"PK"):
        try:
            with zipfile.ZipFile(path) as archive:
                if "word/document.xml" in archive.namelist():
                    return "docx"
        except (zipfile.BadZipFile, OSError) as error:
            raise UnreadableDocumentError("a damaged archive") from error
    raise UnsupportedDocumentError("only PDF and DOCX are read")


def _clip(text: str, limit: int) -> str:
    cleaned = text.replace("\x00", "").strip()
    return cleaned[:limit]


def _pdf_text_layer(path: Path, config: VisionConfig) -> tuple[str, int]:
    try:
        reader = PdfReader(str(path), strict=False)
        locked = reader.is_encrypted and not reader.decrypt("")
        total = 0 if locked else len(reader.pages)
        parts = (
            []
            if locked
            else [page.extract_text() or "" for page in reader.pages[: config.max_pages]]
        )
    except (
        PyPdfError,
        OSError,
        ValueError,
        KeyError,
        RecursionError,
        NotImplementedError,
    ) as error:
        raise UnreadableDocumentError(type(error).__name__) from error
    if locked:
        raise UnsupportedDocumentError("an encrypted PDF")
    return "\n\n".join(parts), min(total, config.max_pages)


def _docling(path: Path, config: VisionConfig) -> tuple[str, int] | None:
    """Docling's reading of a document, or `None` when it is not installed."""
    try:
        converter_module = importlib.import_module("docling.document_converter")
    except ImportError:
        return None
    converter: Any = converter_module.DocumentConverter()
    try:
        result: Any = converter.convert(str(path), max_num_pages=config.max_pages)
        document: Any = result.document
        text = str(document.export_to_markdown())
        pages = len(getattr(document, "pages", {}) or {}) or 1
    except Exception as error:
        raise UnreadableDocumentError(type(error).__name__) from error
    return text, min(pages, config.max_pages)


def _docx(path: Path, config: VisionConfig) -> tuple[str, int]:
    docx = importlib.import_module("docx")
    try:
        document: Any = docx.Document(str(path))
    except Exception as error:
        raise UnreadableDocumentError(type(error).__name__) from error
    limit = config.max_pages * CHARS_PER_PAGE
    parts: list[str] = [str(paragraph.text) for paragraph in document.paragraphs]
    parts.extend(
        " | ".join(str(cell.text).strip() for cell in row.cells)
        for table in document.tables
        for row in table.rows
    )
    text = "\n".join(part for part in parts if part.strip())[:limit]
    pages = max(1, -(-len(text) // CHARS_PER_PAGE))
    return text, pages


def extract(path: Path, config: VisionConfig) -> DocumentText:
    kind = _kind(path)
    if kind == "docx":
        text, pages = _docx(path, config)
        return DocumentText(_clip(text, config.max_text_chars), pages, "python-docx")
    text, pages = _pdf_text_layer(path, config)
    if len(text.strip()) >= MIN_TEXT_LAYER_CHARS:
        return DocumentText(_clip(text, config.max_text_chars), pages, "pypdf")
    scanned = _docling(path, config)
    if scanned is None:
        raise UnsupportedDocumentError("a PDF without a text layer, and Docling is not installed")
    return DocumentText(_clip(scanned[0], config.max_text_chars), scanned[1], "docling")
