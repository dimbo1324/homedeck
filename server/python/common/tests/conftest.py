import logging
import os
from collections.abc import Iterator
from pathlib import Path

import pytest
import respx
import structlog
from common_helpers import Logs, Recorder

from homedeck_common.logging import processes
from homedeck_common.logging.runtime import stop_following


def pytest_configure(config: pytest.Config) -> None:
    config.addinivalue_line(
        "markers", "integration: needs Docker (testcontainers); skipped by default"
    )


def pytest_collection_modifyitems(config: pytest.Config, items: list[pytest.Item]) -> None:
    if os.environ.get("HOMEDECK_INTEGRATION") == "1":
        return
    skip = pytest.mark.skip(reason="integration test: set HOMEDECK_INTEGRATION=1 (needs Docker)")
    for item in items:
        if "integration" in item.keywords:
            item.add_marker(skip)


def _levels() -> dict[str, int]:
    loggers = logging.getLogger().manager.loggerDict
    return {name: item.level for name, item in loggers.items() if isinstance(item, logging.Logger)}


@pytest.fixture
def restore_logging() -> Iterator[None]:
    """`configure_logging` changes process-wide state; put it back afterwards."""
    root = logging.getLogger()
    handlers, level, before = list(root.handlers), root.level, _levels()
    yield
    stop_following()
    processes.set_starts(False)
    root.handlers[:] = handlers
    root.setLevel(level)
    for name in _levels():
        logging.getLogger(name).setLevel(before.get(name, logging.NOTSET))
    structlog.reset_defaults()
    structlog.contextvars.clear_contextvars()


@pytest.fixture
def logs(restore_logging: None, tmp_path: Path) -> Logs:
    return Logs(tmp_path)


@pytest.fixture
def http(respx_mock: respx.MockRouter) -> Recorder:
    recorder = Recorder()
    respx_mock.route().mock(side_effect=recorder.handle)
    return recorder
