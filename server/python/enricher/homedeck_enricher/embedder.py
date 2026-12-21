"""bge-m3 on the CPU through sentence-transformers: loaded once, 1024 dimensions,
normalised, batched. `encode` blocks, so it runs in a thread; one lock serialises every
caller, and a long list is cut into chunks with the lock released between them, so an
agent's query never waits behind a whole backfill batch."""

import asyncio
import os
from typing import Any, Final

import numpy as np

from homedeck_common.logging import get_logger
from homedeck_enricher.textrules import clip
from homedeck_enricher.vectors import DIM, Vector

MODEL_ID: Final = "BAAI/bge-m3"
MODEL_TAG: Final = "bge-m3"
MAX_SEQ_LENGTH: Final = 512
CHUNK: Final = 16

log = get_logger(__name__)


class Embedder:
    def __init__(self, model_id: str = MODEL_ID, threads: int | None = None) -> None:
        self._model_id = model_id
        self._threads = threads or max(1, min(4, os.cpu_count() or 2))
        self._model: Any = None
        self._lock = asyncio.Lock()
        self.ready = asyncio.Event()

    @property
    def threads(self) -> int:
        return self._threads

    @property
    def tag(self) -> str:
        return MODEL_TAG

    @property
    def loaded(self) -> bool:
        return self.ready.is_set()

    async def load(self) -> None:
        try:
            await asyncio.to_thread(self._load_blocking)
        except OSError:
            log.warning(
                "the embedding model is not downloaded or cannot be read",
                model=MODEL_TAG,
                fix="docker compose --profile setup run --rm models",
            )
            raise
        self.ready.set()
        log.info("embedding model loaded", model=MODEL_TAG, threads=self._threads)

    def _load_blocking(self) -> None:
        import torch
        from sentence_transformers import SentenceTransformer

        torch.set_num_threads(self._threads)
        model = SentenceTransformer(self._model_id, device="cpu")
        model.max_seq_length = MAX_SEQ_LENGTH
        dimension = model.get_embedding_dimension()
        if dimension != DIM:
            raise RuntimeError(f"the model has {dimension} dimensions where {DIM} are stored")
        self._model = model

    def _encode_blocking(self, texts: list[str]) -> Vector:
        encoded = self._model.encode(
            texts,
            batch_size=CHUNK,
            normalize_embeddings=True,
            convert_to_numpy=True,
            show_progress_bar=False,
        )
        return np.asarray(encoded, dtype=np.float32)

    async def embed(self, texts: list[str]) -> list[Vector]:
        """One normalised vector per text, in order."""
        if not texts:
            return []
        if self._model is None:
            raise RuntimeError("the embedding model is not loaded")
        clipped = [clip(text) for text in texts]
        out: list[Vector] = []
        for start in range(0, len(clipped), CHUNK):
            chunk = clipped[start : start + CHUNK]
            async with self._lock:
                matrix = await asyncio.to_thread(self._encode_blocking, chunk)
            out.extend(matrix[row] for row in range(matrix.shape[0]))
        return out
