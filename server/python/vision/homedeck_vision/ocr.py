"""Tesseract OCR (spec F-VI-1) and the picture preparation shared with the picture model.

Everything here is blocking and CPU-bound: callers run it with `asyncio.to_thread`. A picture
is a message from a chat, so its text never reaches a log.
"""

import base64
import io
from dataclasses import dataclass
from pathlib import Path
from typing import Any, cast

import pytesseract
from PIL import Image, ImageOps, UnidentifiedImageError

from homedeck_vision.config import VisionConfig

MAX_PIXELS = 100_000_000
#: Pictures smaller than this on their short side are enlarged for Tesseract.
UPSCALE_BELOW = 1000
MAX_OCR_SIDE = 4000
VLM_MAX_SIDE = 1024
#: Fewer letters and digits than this is noise, not text.
MIN_ALNUM = 3
TESSERACT_TIMEOUT_S = 90

Image.MAX_IMAGE_PIXELS = MAX_PIXELS


class UnreadableImageError(Exception):
    """The file is not a picture this build can open (or is absurdly large)."""


@dataclass(frozen=True, slots=True)
class OcrResult:
    text: str
    mean_confidence: float


def _open(path: Path) -> Image.Image:
    try:
        with Image.open(path) as opened:
            opened.load()
            return ImageOps.exif_transpose(opened) or opened.copy()
    except (UnidentifiedImageError, OSError, Image.DecompressionBombError, ValueError) as error:
        raise UnreadableImageError(type(error).__name__) from error


def _prepare(image: Image.Image) -> Image.Image:
    """Grayscale, enlarged when small, contrast stretched: light work that helps Tesseract on
    phone screenshots and photographed pages."""
    gray = ImageOps.grayscale(image)
    short_side = min(gray.size)
    if 0 < short_side < UPSCALE_BELOW:
        factor = min(UPSCALE_BELOW / short_side, 3.0, MAX_OCR_SIDE / max(gray.size))
        if factor > 1.0:
            gray = gray.resize(
                (round(gray.width * factor), round(gray.height * factor)), Image.Resampling.LANCZOS
            )
    return ImageOps.autocontrast(gray)


def _alnum(text: str) -> int:
    return sum(1 for char in text if char.isalnum())


def recognize(path: Path, config: VisionConfig) -> OcrResult:
    """The text Tesseract reads with enough confidence, lines kept, or an empty result."""
    if config.tesseract_cmd:
        pytesseract.pytesseract.tesseract_cmd = config.tesseract_cmd
    image = _prepare(_open(path))
    data = cast(
        "dict[str, list[Any]]",
        pytesseract.image_to_data(  # pyright: ignore[reportUnknownMemberType, reportUnknownArgumentType]
            image,
            lang=config.ocr_languages,
            config="--psm 3",
            output_type=pytesseract.Output.DICT,
            timeout=TESSERACT_TIMEOUT_S,
        ),
    )
    lines: dict[tuple[int, int, int], list[str]] = {}
    confidences: list[float] = []
    for index, raw_word in enumerate(data["text"]):
        word = str(raw_word).strip()
        if not word:
            continue
        try:
            confidence = float(data["conf"][index])
        except (TypeError, ValueError):
            continue
        if confidence < config.min_word_confidence:
            continue
        key = (
            int(data["block_num"][index]),
            int(data["par_num"][index]),
            int(data["line_num"][index]),
        )
        lines.setdefault(key, []).append(word)
        confidences.append(confidence)
    text = "\n".join(" ".join(words) for _key, words in sorted(lines.items())).replace("\x00", "")
    if _alnum(text) < MIN_ALNUM:
        return OcrResult("", 0.0)
    return OcrResult(text, sum(confidences) / len(confidences))


def data_url(path: Path) -> str:
    """The picture as a JPEG data URL, at most `VLM_MAX_SIDE` on its long side: what the
    picture model is sent."""
    image = _open(path)
    image.thumbnail((VLM_MAX_SIDE, VLM_MAX_SIDE), Image.Resampling.LANCZOS)
    if image.mode not in ("RGB", "L"):
        image = image.convert("RGB")
    buffer = io.BytesIO()
    image.save(buffer, format="JPEG", quality=85)
    return "data:image/jpeg;base64," + base64.b64encode(buffer.getvalue()).decode("ascii")
