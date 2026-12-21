"""What changed in each release, in a few Russian lines for the owner, newest first. The
English changelog is `server/CHANGELOG.md`; a test checks that both name the same releases."""

from dataclasses import dataclass
from typing import Final


@dataclass(frozen=True, slots=True)
class Release:
    version: str
    date: str
    summary: str


RELEASES: Final[tuple[Release, ...]] = (
    Release(
        "0.1.0",
        "2026-12-21",
        "Первый выпуск с учётом сроков хранения и версий: резервные копии, отчёты, "
        "лимит расходов на модели, лёгкий режим для машины с малой памятью и "
        "единый раздел [retention] в настройках.",
    ),
)
