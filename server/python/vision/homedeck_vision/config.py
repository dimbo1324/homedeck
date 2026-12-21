"""Settings of the vision service from the environment."""

import os
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Self

from homedeck_common.errors import ConfigError


def _number(env: Mapping[str, str], name: str, default: float, low: float, high: float) -> float:
    raw = env.get(name, "").strip()
    if not raw:
        return default
    try:
        value = float(raw)
    except ValueError as error:
        raise ConfigError(f"{name} is not a number") from error
    if not low <= value <= high:
        raise ConfigError(f"{name} must be between {low:g} and {high:g}")
    return value


@dataclass(frozen=True, slots=True)
class VisionConfig:
    ocr_languages: str
    tesseract_cmd: str | None
    #: Jobs handled at once; OCR is CPU work, the GPU is serialised by its lock anyway.
    concurrency: int
    #: A word below this Tesseract confidence (0-100) is not kept.
    min_word_confidence: float
    #: OCR text shorter than this sends a photo to the picture model (spec §6.3 level 3).
    short_ocr_chars: int
    #: How long a photo of an album waits for the rest of it before describing it.
    album_wait_seconds: float
    album_max_images: int
    max_pages: int
    max_text_chars: int
    max_image_bytes: int
    max_document_bytes: int
    #: `HOMEDECK_VISION=off` (the light machine profile): every job ends `skipped` with a reason.
    enabled: bool = True

    @classmethod
    def from_env(cls, environ: Mapping[str, str] | None = None) -> Self:
        env = os.environ if environ is None else environ
        return cls(
            ocr_languages=env.get("VISION_OCR_LANGS", "").strip() or "rus+spa+eng",
            tesseract_cmd=env.get("TESSERACT_CMD", "").strip() or None,
            concurrency=int(_number(env, "VISION_CONCURRENCY", 2, 1, 8)),
            min_word_confidence=_number(env, "VISION_MIN_WORD_CONFIDENCE", 45, 0, 100),
            short_ocr_chars=int(_number(env, "VISION_SHORT_OCR_CHARS", 40, 0, 10_000)),
            album_wait_seconds=_number(env, "VISION_ALBUM_WAIT_SECONDS", 8, 0, 120),
            album_max_images=int(_number(env, "VISION_ALBUM_MAX_IMAGES", 4, 1, 8)),
            max_pages=int(_number(env, "VISION_MAX_PAGES", 30, 1, 200)),
            max_text_chars=int(_number(env, "VISION_MAX_TEXT_CHARS", 200_000, 1_000, 2_000_000)),
            max_image_bytes=int(_number(env, "VISION_MAX_IMAGE_MB", 40, 1, 200)) * 1024 * 1024,
            max_document_bytes=int(_number(env, "VISION_MAX_DOCUMENT_MB", 60, 1, 500))
            * 1024
            * 1024,
            enabled=env.get("HOMEDECK_VISION", "").strip().lower() != "off",
        )
