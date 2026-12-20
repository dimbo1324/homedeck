"""Shared fixtures. Everything is invented data; nothing touches the network or a real DNS."""

import socket
from collections.abc import Callable
from typing import Any

import pytest

from homedeck_common.settings import LinkerConfig
from homedeck_linker import guard

Answers = dict[str, list[str]]


def address_info(address: str, port: int) -> tuple[Any, ...]:
    family = socket.AF_INET6 if ":" in address else socket.AF_INET
    return (family, socket.SOCK_STREAM, socket.IPPROTO_TCP, "", (address, port))


@pytest.fixture
def dns(monkeypatch: pytest.MonkeyPatch) -> Callable[[Answers], list[str]]:
    """Installs a resolver that answers from a table; returns the list of names asked."""
    asked: list[str] = []

    def install(answers: Answers) -> list[str]:
        async def lookup(name: str, port: int) -> list[tuple[Any, ...]]:
            asked.append(name)
            if name not in answers:
                raise socket.gaierror(socket.EAI_NONAME, "not found")
            return [address_info(address, port) for address in answers[name]]

        monkeypatch.setattr(guard, "_lookup", lookup)
        return asked

    return install


@pytest.fixture
def config() -> LinkerConfig:
    return LinkerConfig(
        timeout_s=5,
        max_bytes=2000,
        max_redirects=3,
        per_domain_interval_s=0.0,
        max_text_chars=500,
        js_fallback_below_chars=100,
        youtube_audio=False,
    )
