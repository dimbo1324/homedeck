# pyright: basic, reportPrivateImportUsage=false
"""Fixtures of the vision tests, and the integration switch."""

import asyncio
import os
from pathlib import Path
from typing import Any

import pytest
from vision_support import FakeGuard, FakeStore

from homedeck_vision import pipeline, store


def pytest_configure(config: pytest.Config) -> None:
    config.addinivalue_line("markers", "integration: needs Docker (Postgres); skipped by default")


def pytest_collection_modifyitems(config: pytest.Config, items: list[pytest.Item]) -> None:
    if os.environ.get("HOMEDECK_INTEGRATION") == "1":
        return
    skip = pytest.mark.skip(reason="integration test: set HOMEDECK_INTEGRATION=1 (needs Docker)")
    for item in items:
        if "integration" in item.keywords:
            item.add_marker(skip)


@pytest.fixture
def fake_store(monkeypatch: pytest.MonkeyPatch) -> FakeStore:
    fake = FakeStore()
    for name in (
        "blob",
        "finish",
        "mark",
        "description_of",
        "album",
        "share_description",
        "wait_for_part",
        "waiting_for_part",
    ):
        monkeypatch.setattr(store, name, getattr(fake, name))
    return fake


@pytest.fixture
def journal(monkeypatch: pytest.MonkeyPatch) -> list[str]:
    """The order of lock, model call and unlock; the GPU lock is patched to record it."""
    events: list[str] = []

    async def acquire(_bus: Any, holder: str, _stop: asyncio.Event) -> FakeGuard:
        events.append(f"acquire:{holder}")
        return FakeGuard(events)

    monkeypatch.setattr(pipeline.gpu_lock, "acquire", acquire)
    return events


@pytest.fixture
def archive(tmp_path: Path) -> Path:
    (tmp_path / "chat" / "media").mkdir(parents=True)
    return tmp_path
