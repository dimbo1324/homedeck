"""How much the enricher takes on, from the machine it runs on (Q71): torch threads leave two
processor threads to everything else, and the batch of messages embedded together follows the
memory. `HOMEDECK_EMBED_THREADS` and `HOMEDECK_EMBED_BATCH` override either, because detection
can be wrong."""

import os
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Final

from homedeck_common.machine import Machine

KEEP_THREADS: Final = 2

#: Memory at least (MB) -> messages per batch. The model alone takes about 2.5 GB.
BATCH_BY_MEMORY: Final = ((12_000, 64), (6_000, 32), (3_000, 16), (0, 8))
#: When the machine does not say how much memory it has.
BATCH_WITHOUT_MEMORY: Final = 16


@dataclass(frozen=True, slots=True)
class Sizing:
    threads: int
    batch_items: int


def _positive(environ: Mapping[str, str], name: str) -> int | None:
    value = environ.get(name, "").strip()
    return int(value) if value.isdigit() and int(value) > 0 else None


def batch_for(memory_mb: int | None) -> int:
    if memory_mb is None:
        return BATCH_WITHOUT_MEMORY
    return next(items for floor, items in BATCH_BY_MEMORY if memory_mb >= floor)


def choose(machine: Machine, environ: Mapping[str, str] | None = None) -> Sizing:
    env = os.environ if environ is None else environ
    return Sizing(
        threads=_positive(env, "HOMEDECK_EMBED_THREADS") or machine.worker_threads(KEEP_THREADS),
        batch_items=_positive(env, "HOMEDECK_EMBED_BATCH") or batch_for(machine.memory_mb),
    )
