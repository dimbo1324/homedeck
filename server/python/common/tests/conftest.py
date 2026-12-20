import logging
import os
from collections.abc import Iterator

import pytest
import respx
import structlog
from common_helpers import Recorder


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


@pytest.fixture
def restore_logging() -> Iterator[None]:
    """`configure_logging` changes process-wide state; put it back afterwards."""
    root = logging.getLogger()
    handlers, level = list(root.handlers), root.level
    yield
    root.handlers[:] = handlers
    root.setLevel(level)
    for name in ("httpx", "httpcore", "aiohttp.access", "nats"):
        logging.getLogger(name).setLevel(logging.NOTSET)
    structlog.reset_defaults()


@pytest.fixture
def http(respx_mock: respx.MockRouter) -> Recorder:
    recorder = Recorder()
    respx_mock.route().mock(side_effect=recorder.handle)
    return recorder
