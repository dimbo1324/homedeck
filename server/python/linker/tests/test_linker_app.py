# pyright: reportPrivateUsage=false
from typing import Any

import pytest

from homedeck_common.errors import ConfigError
from homedeck_common.settings import ServiceEnv
from homedeck_linker import ROBOTS_TOKEN, SERVICE, USER_AGENT, app


def test_the_service_identity_matches_its_nats_user_and_heartbeat_subject() -> None:
    assert SERVICE == "linker"
    assert USER_AGENT.startswith(f"{ROBOTS_TOKEN}/")


def test_the_user_agent_names_the_program_and_no_person() -> None:
    lowered = USER_AGENT.lower()
    assert "robots.txt" in lowered
    assert "@" not in USER_AGENT
    assert "http" not in lowered


def test_the_version_comes_from_the_package_or_is_a_placeholder(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    assert app._version()
    from importlib import metadata

    def missing(name: str) -> str:
        raise metadata.PackageNotFoundError(name)

    monkeypatch.setattr(app.metadata, "version", missing)
    assert app._version() == "0.0.0"


def test_the_consumer_is_the_linker_durable_with_modest_concurrency() -> None:
    assert app.CONCURRENCY == 4


async def test_an_unusable_configuration_ends_the_process_with_code_two(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def broken(service: str, environ: object = None) -> ServiceEnv:
        raise ConfigError("bad")

    def silent(*_args: Any, **_kwargs: Any) -> None:
        return None

    monkeypatch.setattr(app, "configure_logging", silent)
    monkeypatch.setattr(app.ServiceEnv, "from_env", staticmethod(broken))
    assert await app.main() == 2
