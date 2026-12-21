"""Fixtures for tests that read what a service logged. A test module of another package imports
them by name (`from log_fixtures import logs, restore_logging`)."""

import logging
from collections.abc import Iterator
from pathlib import Path

import pytest
import structlog
from common_helpers import Logs

from homedeck_common.logging import processes
from homedeck_common.logging.runtime import stop_following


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
