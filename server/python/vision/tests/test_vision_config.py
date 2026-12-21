# pyright: basic
import pytest

from homedeck_common.errors import ConfigError
from homedeck_vision.config import VisionConfig


def test_the_defaults_are_the_specs() -> None:
    config = VisionConfig.from_env({})
    assert config.ocr_languages == "rus+spa+eng"
    assert config.tesseract_cmd is None
    assert (config.concurrency, config.short_ocr_chars, config.max_pages) == (2, 40, 30)
    assert config.min_word_confidence == 45
    assert config.album_max_images == 4
    assert config.max_image_bytes == 40 * 1024 * 1024
    assert config.max_document_bytes == 60 * 1024 * 1024


def test_every_setting_can_be_overridden() -> None:
    config = VisionConfig.from_env(
        {
            "VISION_OCR_LANGS": "eng",
            "TESSERACT_CMD": "/opt/tesseract",
            "VISION_CONCURRENCY": "4",
            "VISION_MIN_WORD_CONFIDENCE": "60.5",
            "VISION_SHORT_OCR_CHARS": "10",
            "VISION_ALBUM_WAIT_SECONDS": "1.5",
            "VISION_ALBUM_MAX_IMAGES": "2",
            "VISION_MAX_PAGES": "5",
            "VISION_MAX_TEXT_CHARS": "5000",
            "VISION_MAX_IMAGE_MB": "2",
            "VISION_MAX_DOCUMENT_MB": "3",
        }
    )
    assert config.ocr_languages == "eng"
    assert config.tesseract_cmd == "/opt/tesseract"
    assert config.concurrency == 4
    assert config.min_word_confidence == 60.5
    assert config.album_wait_seconds == 1.5
    assert config.max_pages == 5
    assert config.max_image_bytes == 2 * 1024 * 1024
    assert config.max_document_bytes == 3 * 1024 * 1024


def test_blank_values_fall_back_to_the_defaults() -> None:
    config = VisionConfig.from_env({"VISION_OCR_LANGS": "  ", "VISION_CONCURRENCY": " "})
    assert config.ocr_languages == "rus+spa+eng"
    assert config.concurrency == 2


@pytest.mark.parametrize(
    ("name", "value"),
    [
        ("VISION_CONCURRENCY", "0"),
        ("VISION_CONCURRENCY", "99"),
        ("VISION_MIN_WORD_CONFIDENCE", "101"),
        ("VISION_MAX_PAGES", "many"),
        ("VISION_ALBUM_MAX_IMAGES", "-1"),
    ],
)
def test_a_value_out_of_range_or_not_a_number_is_refused(name: str, value: str) -> None:
    with pytest.raises(ConfigError):
        VisionConfig.from_env({name: value})


@pytest.mark.parametrize(
    ("value", "enabled"), [("", True), ("on", True), ("off", False), (" OFF ", False)]
)
def test_vision_is_switched_off_by_the_machine_profile(value: str, enabled: bool) -> None:
    assert VisionConfig.from_env({"HOMEDECK_VISION": value}).enabled is enabled
