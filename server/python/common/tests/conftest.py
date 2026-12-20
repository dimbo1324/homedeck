import logging
from collections.abc import Iterator

import pytest
import respx
import structlog

from common_helpers import Recorder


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
