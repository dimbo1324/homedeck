# pyright: basic, reportPrivateImportUsage=false
import base64
import io
from collections.abc import Sequence
from pathlib import Path
from typing import Any

import pytest
from PIL import Image
from vision_support import make_config

from homedeck_vision import ocr


def save(
    path: Path, size: tuple[int, int] = (200, 100), mode: str = "RGB", fmt: str = "PNG"
) -> Path:
    Image.new(mode, size, "white").save(path, format=fmt)
    return path


def data(words: Sequence[tuple[str, float | str, int]]) -> dict[str, list[Any]]:
    """Tesseract's `image_to_data` dict for words `(text, confidence, line)` in one block."""
    return {
        "text": [w[0] for w in words],
        "conf": [w[1] for w in words],
        "block_num": [1] * len(words),
        "par_num": [1] * len(words),
        "line_num": [w[2] for w in words],
    }


@pytest.fixture
def tesseract(monkeypatch: pytest.MonkeyPatch) -> dict[str, Any]:
    state: dict[str, Any] = {"data": data([]), "calls": []}

    def image_to_data(image: Image.Image, **kwargs: Any) -> dict[str, list[Any]]:
        state["calls"].append((image.size, image.mode, kwargs))
        return state["data"]

    monkeypatch.setattr(ocr.pytesseract, "image_to_data", image_to_data)
    return state


def test_words_above_the_confidence_floor_are_kept_line_by_line(
    tmp_path: Path, tesseract: dict[str, Any]
) -> None:
    tesseract["data"] = data(
        [("Hello", 96, 1), ("world", 91, 1), ("Second", 80, 2), ("line", 70, 2)]
    )
    result = ocr.recognize(save(tmp_path / "a.png"), make_config())
    assert result.text == "Hello world\nSecond line"
    assert result.mean_confidence == pytest.approx((96 + 91 + 80 + 70) / 4)


def test_low_confidence_words_blanks_and_non_numbers_are_dropped(
    tmp_path: Path, tesseract: dict[str, Any]
) -> None:
    tesseract["data"] = data(
        [
            ("keep", 90, 1),
            ("noise", 44.9, 1),
            ("", 99, 1),
            ("  ", 99, 1),
            ("bad", "n/a", 1),
            ("edge", 45, 2),
        ]
    )
    assert ocr.recognize(save(tmp_path / "a.png"), make_config()).text == "keep\nedge"


def test_the_floor_is_the_configured_one(tmp_path: Path, tesseract: dict[str, Any]) -> None:
    tesseract["data"] = data([("maybe", 60, 1)])
    assert ocr.recognize(save(tmp_path / "a.png"), make_config(min_word_confidence=70)).text == ""
    assert (
        ocr.recognize(save(tmp_path / "a.png"), make_config(min_word_confidence=50)).text == "maybe"
    )


@pytest.mark.parametrize(
    "words", [[], [("|", 99, 1)], [("a", 99, 1), ("!", 99, 1)], [("--", 99, 1)]]
)
def test_less_than_three_letters_or_digits_is_noise_not_text(
    tmp_path: Path, tesseract: dict[str, Any], words: list[tuple[str, float, int]]
) -> None:
    tesseract["data"] = data(words)
    result = ocr.recognize(save(tmp_path / "a.png"), make_config())
    assert (result.text, result.mean_confidence) == ("", 0.0)


def test_cyrillic_and_digits_count_as_text(tmp_path: Path, tesseract: dict[str, Any]) -> None:
    tesseract["data"] = data([("Чек", 88, 1), ("№12", 77, 1)])
    assert ocr.recognize(save(tmp_path / "a.png"), make_config()).text == "Чек №12"


def test_nul_characters_never_leave_the_function(tmp_path: Path, tesseract: dict[str, Any]) -> None:
    tesseract["data"] = data([("ab\x00cd", 90, 1)])
    assert "\x00" not in ocr.recognize(save(tmp_path / "a.png"), make_config()).text


def test_the_languages_and_the_timeout_reach_tesseract_and_the_command_can_be_set(
    tmp_path: Path, tesseract: dict[str, Any]
) -> None:
    ocr.recognize(
        save(tmp_path / "a.png"), make_config(ocr_languages="eng", tesseract_cmd="/opt/tesseract")
    )
    kwargs = tesseract["calls"][0][2]
    assert kwargs["lang"] == "eng"
    assert kwargs["timeout"] == ocr.TESSERACT_TIMEOUT_S
    assert ocr.pytesseract.pytesseract.tesseract_cmd == "/opt/tesseract"


def test_a_small_picture_is_enlarged_and_made_gray_before_tesseract(
    tmp_path: Path, tesseract: dict[str, Any]
) -> None:
    ocr.recognize(save(tmp_path / "a.png", size=(300, 200)), make_config())
    size, mode, _ = tesseract["calls"][0]
    assert mode == "L"
    assert size == (900, 600)  # three times: the cap


def test_a_big_picture_is_not_enlarged(tmp_path: Path, tesseract: dict[str, Any]) -> None:
    ocr.recognize(save(tmp_path / "a.png", size=(1500, 1200)), make_config())
    assert tesseract["calls"][0][0] == (1500, 1200)


def test_enlarging_never_passes_the_side_cap(tmp_path: Path, tesseract: dict[str, Any]) -> None:
    ocr.recognize(save(tmp_path / "a.png", size=(3900, 100)), make_config())
    assert max(tesseract["calls"][0][0]) <= ocr.MAX_OCR_SIDE


def test_the_exif_orientation_is_applied(tmp_path: Path, tesseract: dict[str, Any]) -> None:
    path = tmp_path / "rotated.jpg"
    image = Image.new("RGB", (1200, 1100), "white")
    exif = Image.Exif()
    exif[0x0112] = 6  # rotate 90 degrees clockwise to display
    image.save(path, format="JPEG", exif=exif)
    ocr.recognize(path, make_config())
    assert tesseract["calls"][0][0] == (1100, 1200)


@pytest.mark.parametrize("content", [b"", b"not a picture", b"\x89PNG\r\n\x1a\ntruncated"])
def test_a_file_that_is_not_a_picture_is_unreadable(
    tmp_path: Path, tesseract: dict[str, Any], content: bytes
) -> None:
    path = tmp_path / "bad.png"
    path.write_bytes(content)
    with pytest.raises(ocr.UnreadableImageError):
        ocr.recognize(path, make_config())
    assert tesseract["calls"] == []


def test_a_picture_with_absurd_dimensions_is_refused(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(Image, "MAX_IMAGE_PIXELS", 1000)
    path = save(tmp_path / "big.png", size=(500, 500))
    with pytest.raises(ocr.UnreadableImageError):
        ocr.data_url(path)


def test_the_picture_model_gets_a_jpeg_data_url_at_most_1024_on_its_long_side(
    tmp_path: Path,
) -> None:
    url = ocr.data_url(save(tmp_path / "a.png", size=(3000, 1500)))
    prefix = "data:image/jpeg;base64,"
    assert url.startswith(prefix)
    image = Image.open(io.BytesIO(base64.b64decode(url[len(prefix) :])))
    assert image.format == "JPEG"
    assert max(image.size) == ocr.VLM_MAX_SIDE
    assert image.size == (1024, 512)


def test_a_picture_with_transparency_still_becomes_a_jpeg(tmp_path: Path) -> None:
    url = ocr.data_url(save(tmp_path / "a.png", size=(10, 10), mode="RGBA"))
    assert url.startswith("data:image/jpeg;base64,")


def test_a_small_picture_is_not_enlarged_for_the_model(tmp_path: Path) -> None:
    url = ocr.data_url(save(tmp_path / "a.png", size=(100, 50)))
    image = Image.open(io.BytesIO(base64.b64decode(url.split(",", 1)[1])))
    assert image.size == (100, 50)
