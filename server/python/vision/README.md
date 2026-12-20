# homedeck-vision

Pictures and documents (spec §6.5). Consumes `media.photo` and `media.document` (durable `vision`,
two jobs at a time, `in_progress` every 60 s) and publishes `enrich.done.ocr`, `.vision`, `.document`
(or `.failed`). Run with `python -m homedeck_vision`.

- **Reuse** (F-VI-6): a result in `media_blobs` for the file's SHA-256 (kinds `ocr`, `vision`,
  `document`) is copied to `message_media` and announced; no work. A cached OCR-only result is
  upgraded with a description when the new job needs one.
- **OCR** (F-VI-1): Tesseract `rus+spa+eng` (`VISION_OCR_LANGS`) in a thread, after EXIF rotation,
  grayscale, enlargement of small pictures and contrast stretch; words under confidence 45 are dropped.
- **Description** (F-VI-2/3, level 3): only when OCR text is shorter than 40 characters
  (`VISION_SHORT_OCR_CHARS`) or the job is a `candidate`. LiteLLM alias `local-small` (always local),
  the picture as a data URL, the prompt "опиши для поиска, по-русски, до 80 слов, перечисли текст и
  объекты", under the GPU lock (holder `vision`). Photos of one album wait `VISION_ALBUM_WAIT_SECONDS`
  (8) for the rest, are described in one call (up to 4 pictures), and every member gets the description.
- **Documents** (F-VI-4): PDF text layer through pypdf, first 30 pages; a PDF with no text layer goes
  to Docling when installed (`uv sync --extra docling`; its models must be baked into the image,
  the container has no network), else the row is `skipped`. DOCX through python-docx. Other types are
  `skipped`. PyMuPDF is not used (AGPL).
- Stickers, GIFs and video (by mime) are skipped defensively (F-VI-5).
- Files are found under `HOMEDECK_ARCHIVE_DIR` only: no absolute path, no `..`, no link on the way.
- Permanent failures set `failed`, publish `enrich.done.failed` and fail the job; a model, GPU or
  database problem retries. `/readyz` checks NATS, Postgres and the `tesseract` binary.
