"""Vectors in and out of Postgres as pgvector text literals (`'[0.1,0.2,...]'::halfvec`).

The literal form was chosen over the `pgvector` package so that no codec has to be registered
on the connections of the shared pool (`homedeck_common.db` owns their setup).
"""

from typing import Final

import numpy as np
from numpy.typing import NDArray

DIM: Final = 1024

Vector = NDArray[np.float32]


def to_literal(vector: Vector) -> str:
    return "[" + ",".join(f"{value:.6g}" for value in vector.tolist()) + "]"


def from_literal(text: str) -> Vector:
    body = text.strip().removeprefix("[").removesuffix("]")
    return np.array(body.split(","), dtype=np.float32)


def to_cache_bytes(vector: Vector) -> bytes:
    return vector.astype(np.float16).tobytes()


def from_cache_bytes(data: bytes) -> Vector | None:
    if len(data) != DIM * 2:
        return None
    return np.frombuffer(data, dtype=np.float16).astype(np.float32)


def normalise(vector: Vector) -> Vector:
    norm = float(np.linalg.norm(vector))
    return vector if norm == 0.0 else (vector / norm).astype(np.float32)
