# pyright: reportPrivateUsage=false
import io

import pytest
from pypdf import PdfWriter

from homedeck_linker import extract
from homedeck_linker.errors import Unsupported

ARTICLE = """<!doctype html><html lang="es"><head><title>Cuentas bancarias en Uruguay</title></head><body>
<nav><a href="/">Inicio</a><a href="/x">Otro</a></nav>
<article><h1>Cuentas bancarias en Uruguay</h1>
<p>Abrir una cuenta en un banco uruguayo requiere pasaporte, comprobante de domicilio y una carta de referencia.
Los plazos varían según la sucursal, y algunos bancos piden además el certificado de residencia en trámite.</p>
<p>La comisión mensual depende del tipo de cuenta, y las transferencias internacionales tienen un costo fijo
que conviene comparar antes de elegir. Esta nota es un texto inventado para las pruebas del lector de enlaces.</p>
</article><footer>Contacto | Términos</footer></body></html>"""  # noqa: E501

SHELL = (
    '<html><head><title>App</title></head><body><div id="root"></div>'
    '<script src="/a.js"></script></body></html>'
)


def make_pdf(pages: list[str], title: str | None = None) -> bytes:
    objects: list[bytes] = []

    def add(body: str) -> int:
        objects.append(body.encode("latin-1"))
        return len(objects)

    catalog = add("<< /Type /Catalog /Pages 2 0 R >>")
    pages_id = add("PLACEHOLDER")
    font = add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
    kids: list[int] = []
    for text in pages:
        stream = f"BT /F1 12 Tf 72 720 Td ({text}) Tj ET"
        content = add(f"<< /Length {len(stream)} >>\nstream\n{stream}\nendstream")
        kids.append(
            add(
                f"<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 612 792] "
                f"/Resources << /Font << /F1 {font} 0 R >> >> /Contents {content} 0 R >>"
            )
        )
    refs = " ".join(f"{k} 0 R" for k in kids)
    objects[pages_id - 1] = f"<< /Type /Pages /Kids [{refs}] /Count {len(kids)} >>".encode(
        "latin-1"
    )
    info = add(f"<< /Title ({title}) >>") if title else None
    out = bytearray(b"%PDF-1.4\n")
    offsets: list[int] = []
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += f"{number} 0 obj\n".encode() + body + b"\nendobj\n"
    xref = len(out)
    out += f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode()
    for offset in offsets:
        out += f"{offset:010d} 00000 n \n".encode()
    trailer = f"trailer\n<< /Size {len(objects) + 1} /Root {catalog} 0 R"
    if info:
        trailer += f" /Info {info} 0 R"
    out += (trailer + f" >>\nstartxref\n{xref}\n%%EOF\n").encode()
    return bytes(out)


def test_an_article_gives_its_title_and_main_text_without_the_page_furniture() -> None:
    result = extract.extract_html(ARTICLE, "https://example.org/a", 20_000)
    assert result is not None
    assert result.extractor == "trafilatura"
    assert result.title
    assert "Cuentas bancarias" in result.title
    assert "pasaporte" in result.text
    assert "transferencias internacionales" in result.text
    assert "Términos" not in result.text


def test_bytes_and_text_give_the_same_text() -> None:
    from_text = extract.extract_html(ARTICLE, "https://example.org/a", 20_000)
    from_bytes = extract.extract_html(ARTICLE.encode(), "https://example.org/a", 20_000)
    assert from_text is not None
    assert from_bytes is not None
    assert from_text.text == from_bytes.text


def test_the_text_is_cut_at_the_limit() -> None:
    result = extract.extract_html(ARTICLE, "https://example.org/a", 120)
    assert result is not None
    assert len(result.text) <= 120


def test_the_language_is_a_short_lower_case_code_when_known() -> None:
    result = extract.extract_html(ARTICLE, "https://example.org/a", 20_000)
    assert result is not None
    assert result.lang is None or (
        result.lang == result.lang.lower() and 2 <= len(result.lang) <= 8
    )


@pytest.mark.parametrize(
    "body",
    [
        "",
        "   ",
        "<html><body></body></html>",
        "<html><body><script>var a=1;</script></body></html>",
    ],
)
def test_a_page_without_readable_text_gives_nothing(body: str) -> None:
    assert extract.extract_html(body, "https://example.org/", 1000) is None


def test_a_short_text_has_no_detected_language() -> None:
    assert extract._detect_language("hola") is None


def test_a_script_shell_looks_script_rendered() -> None:
    assert extract.looks_script_rendered(SHELL.encode())


@pytest.mark.parametrize(
    "html",
    [
        '<div id="__next"></div>',
        '<div id="app"></div>',
        "<noscript>Please enable JavaScript to run this app</noscript>",
        "<body data-reactroot></body>",
        "<script>window.__INITIAL_STATE__={}</script>",
        "<script></script><script></script><script></script>",
    ],
)
def test_the_usual_markers_of_an_empty_shell_are_recognised(html: str) -> None:
    assert extract.looks_script_rendered(html.encode())


def test_a_plain_article_does_not_look_script_rendered() -> None:
    assert not extract.looks_script_rendered(ARTICLE.encode())
    assert not extract.looks_script_rendered(
        b"<html><script>1</script><script>2</script><p>text</p></html>"
    )


def test_only_the_start_of_a_huge_page_is_scanned() -> None:
    page = b"<p>" + b"x" * 450_000 + b"</p><script></script><script></script><script></script>"
    assert not extract.looks_script_rendered(page)


def test_a_pdf_gives_its_text_and_title() -> None:
    result = extract.extract_pdf(
        make_pdf(["Hello PDF world", "Second page"], title="Mi documento"), 10_000
    )
    assert "Hello PDF world" in result.text
    assert "Second page" in result.text
    assert result.title == "Mi documento"
    assert result.extractor == "pypdf"


def test_only_the_first_thirty_pages_are_read() -> None:
    result = extract.extract_pdf(make_pdf([f"PAGE{n:02d}" for n in range(1, 36)]), 1_000_000)
    assert "PAGE30" in result.text
    assert "PAGE31" not in result.text


def test_pdf_text_is_cut_at_the_limit() -> None:
    result = extract.extract_pdf(
        make_pdf([f"PAGE{n:02d} " + "word " * 40 for n in range(1, 10)]), 300
    )
    assert len(result.text) <= 300


def test_a_pdf_without_a_text_layer_is_unsupported() -> None:
    writer = PdfWriter()
    writer.add_blank_page(200, 200)
    buffer = io.BytesIO()
    writer.write(buffer)
    with pytest.raises(Unsupported, match="no text layer"):
        extract.extract_pdf(buffer.getvalue(), 1000)


def test_an_encrypted_pdf_is_unsupported() -> None:
    writer = PdfWriter()
    writer.add_blank_page(200, 200)
    writer.encrypt("owner-password")
    buffer = io.BytesIO()
    writer.write(buffer)
    with pytest.raises(Unsupported, match="encrypted"):
        extract.extract_pdf(buffer.getvalue(), 1000)


@pytest.mark.parametrize(
    "body", [b"", b"not a pdf at all", b"%PDF-1.4\ngarbage", bytes(range(256))]
)
def test_something_that_is_not_a_pdf_is_unsupported(body: bytes) -> None:
    with pytest.raises(Unsupported):
        extract.extract_pdf(body, 1000)
