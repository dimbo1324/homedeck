# pyright: basic, reportPrivateImportUsage=false
import importlib
import io
import zipfile
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import docx
import pytest
from pypdf import PdfReader, PdfWriter
from vision_support import make_config

from homedeck_vision import documents

LONG = "This invented sentence is long enough to be a text layer. " * 3


def pdf_with_text(text: str) -> bytes:
    stream = f"BT /F1 12 Tf 72 720 Td ({text}) Tj ET".encode()
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R "
            b"/Resources << /Font << /F1 5 0 R >> >> >>"
        ),
        b"<< /Length %d >>\nstream\n" % len(stream) + stream + b"\nendstream",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    out = b"%PDF-1.4\n"
    offsets: list[int] = []
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % number + body + b"\nendobj\n"
    table = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    out += b"".join(b"%010d 00000 n \n" % offset for offset in offsets)
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (
        len(objects) + 1,
        table,
    )
    return out


def write_pdf(path: Path, pages: int = 1, text: str = LONG, encrypt: str | None = None) -> Path:
    writer = PdfWriter()
    for _ in range(pages):
        writer.append(PdfReader(io.BytesIO(pdf_with_text(text))))
    if encrypt:
        writer.encrypt(encrypt)
    with path.open("wb") as handle:
        writer.write(handle)
    return path


def blank_pdf(path: Path) -> Path:
    writer = PdfWriter()
    writer.add_blank_page(612, 792)
    with path.open("wb") as handle:
        writer.write(handle)
    return path


def write_docx(path: Path, paragraphs: list[str], table: list[list[str]] | None = None) -> Path:
    document = docx.Document()
    for paragraph in paragraphs:
        document.add_paragraph(paragraph)
    if table:
        grid = document.add_table(rows=len(table), cols=len(table[0]))
        for r, row in enumerate(table):
            for c, cell in enumerate(row):
                grid.cell(r, c).text = cell
    document.save(str(path))
    return path


@pytest.fixture
def no_docling(monkeypatch: pytest.MonkeyPatch) -> None:
    real = importlib.import_module

    def fake(name: str, *args: Any) -> Any:
        if name.startswith("docling"):
            raise ImportError(name)
        return real(name, *args)

    monkeypatch.setattr(documents.importlib, "import_module", fake)


def install_docling(
    monkeypatch: pytest.MonkeyPatch, markdown: str, pages: int, calls: list[Any]
) -> None:
    real = importlib.import_module

    class Converter:
        def convert(self, source: str, **kwargs: Any) -> Any:
            calls.append((source, kwargs))
            document = SimpleNamespace(
                export_to_markdown=lambda: markdown, pages=dict.fromkeys(range(pages))
            )
            return SimpleNamespace(document=document)

    def fake(name: str, *args: Any) -> Any:
        if name == "docling.document_converter":
            return SimpleNamespace(DocumentConverter=Converter)
        return real(name, *args)

    monkeypatch.setattr(documents.importlib, "import_module", fake)


def test_a_pdf_with_a_text_layer_is_read_by_pypdf(tmp_path: Path) -> None:
    result = documents.extract(write_pdf(tmp_path / "a.pdf"), make_config())
    assert result.model == "pypdf"
    assert result.pages == 1
    assert "invented sentence" in result.text


def test_only_the_first_pages_are_read(tmp_path: Path) -> None:
    path = write_pdf(tmp_path / "a.pdf", pages=5)
    result = documents.extract(path, make_config(max_pages=2))
    assert result.pages == 2
    assert result.text.count("invented sentence") == 6
    assert documents.extract(path, make_config(max_pages=30)).pages == 5


def test_the_text_is_clipped_to_the_configured_length(tmp_path: Path) -> None:
    result = documents.extract(write_pdf(tmp_path / "a.pdf"), make_config(max_text_chars=1000))
    assert len(result.text) <= 1000


def test_a_scan_without_a_text_layer_needs_docling_and_is_skipped_without_it(
    tmp_path: Path, no_docling: None
) -> None:
    with pytest.raises(documents.UnsupportedDocumentError, match="Docling"):
        documents.extract(blank_pdf(tmp_path / "scan.pdf"), make_config())


def test_a_scan_goes_to_docling_when_it_is_installed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    calls: list[Any] = []
    install_docling(monkeypatch, "# Heading\nrecognised scan text", 7, calls)
    result = documents.extract(blank_pdf(tmp_path / "scan.pdf"), make_config(max_pages=5))
    assert result.model == "docling"
    assert result.text.startswith("# Heading")
    assert result.pages == 5, "the page count is capped"
    assert calls[0][1] == {"max_num_pages": 5}


def test_a_failing_docling_is_an_unreadable_document(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    real = importlib.import_module

    class Broken:
        def convert(self, *_a: Any, **_k: Any) -> Any:
            raise RuntimeError("model missing")

    monkeypatch.setattr(
        documents.importlib,
        "import_module",
        lambda name, *a: (
            SimpleNamespace(DocumentConverter=Broken)
            if name.startswith("docling")
            else real(name, *a)
        ),
    )
    with pytest.raises(documents.UnreadableDocumentError):
        documents.extract(blank_pdf(tmp_path / "scan.pdf"), make_config())


def test_a_text_layer_just_under_the_floor_counts_as_a_scan(
    tmp_path: Path, no_docling: None
) -> None:
    short = "x" * (documents.MIN_TEXT_LAYER_CHARS - 5)
    with pytest.raises(documents.UnsupportedDocumentError):
        documents.extract(write_pdf(tmp_path / "a.pdf", text=short), make_config())


def test_an_encrypted_pdf_is_skipped(tmp_path: Path) -> None:
    with pytest.raises(documents.UnsupportedDocumentError, match="encrypted"):
        documents.extract(write_pdf(tmp_path / "a.pdf", encrypt="password"), make_config())


def test_a_damaged_pdf_is_unreadable(tmp_path: Path) -> None:
    path = tmp_path / "a.pdf"
    path.write_bytes(b"%PDF-1.4\nthis is not a pdf at all")
    with pytest.raises(documents.UnreadableDocumentError):
        documents.extract(path, make_config())


def test_a_docx_gives_its_paragraphs_and_tables(tmp_path: Path) -> None:
    path = write_docx(
        tmp_path / "a.docx", ["First paragraph.", "", "Second paragraph."], [["a", "b"], ["c", "d"]]
    )
    result = documents.extract(path, make_config())
    assert result.model == "python-docx"
    assert result.text.splitlines()[:2] == ["First paragraph.", "Second paragraph."]
    assert "a | b" in result.text
    assert "c | d" in result.text
    assert result.pages == 1


def test_a_long_docx_is_cut_at_thirty_pages_worth(tmp_path: Path) -> None:
    path = write_docx(tmp_path / "a.docx", ["word " * 1000] * 40)
    result = documents.extract(path, make_config(max_pages=2))
    assert len(result.text) <= 2 * documents.CHARS_PER_PAGE
    assert result.pages == 2


@pytest.mark.parametrize("content", [b"plain text file", b"\x89PNG\r\n\x1a\n", b"", b"GIF89a"])
def test_other_kinds_of_file_are_skipped(tmp_path: Path, content: bytes) -> None:
    path = tmp_path / "other.bin"
    path.write_bytes(content)
    with pytest.raises(documents.UnsupportedDocumentError):
        documents.extract(path, make_config())


def test_a_zip_that_is_not_a_docx_is_skipped_and_a_broken_one_is_unreadable(tmp_path: Path) -> None:
    other = tmp_path / "a.zip"
    with zipfile.ZipFile(other, "w") as archive:
        archive.writestr("hello.txt", "hi")
    with pytest.raises(documents.UnsupportedDocumentError):
        documents.extract(other, make_config())
    broken = tmp_path / "b.docx"
    broken.write_bytes(b"PK\x03\x04 truncated")
    with pytest.raises(documents.UnreadableDocumentError):
        documents.extract(broken, make_config())


def test_a_corrupt_docx_inside_a_valid_zip_is_unreadable(tmp_path: Path) -> None:
    path = tmp_path / "a.docx"
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("word/document.xml", "<not-a-document/>")
    with pytest.raises(documents.UnreadableDocumentError):
        documents.extract(path, make_config())


def test_nul_characters_are_removed(tmp_path: Path) -> None:
    assert documents._clip("a\x00b  ", 100) == "ab"
