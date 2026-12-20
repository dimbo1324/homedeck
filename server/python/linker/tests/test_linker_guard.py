# pyright: reportPrivateUsage=false
import asyncio
import ipaddress
import socket
from typing import Any

import pytest
from hypothesis import given
from hypothesis import strategies as st

from homedeck_linker import guard
from homedeck_linker.errors import Blocked, PermanentError, TransientError
from homedeck_linker.guard import ALLOWED_PORTS, is_forbidden, resolve_public

BLOCKED = [
    "0.0.0.0",  # noqa: S104
    "0.1.2.3",
    "10.0.0.1",
    "10.255.255.255",
    "100.64.0.1",
    "100.100.100.100",
    "100.127.255.255",
    "127.0.0.1",
    "127.255.255.254",
    "169.254.0.1",
    "169.254.169.254",
    "172.16.0.1",
    "172.31.255.255",
    "192.0.0.1",
    "192.0.2.1",
    "192.88.99.1",
    "192.168.0.1",
    "192.168.255.255",
    "198.18.0.1",
    "198.19.255.255",
    "198.51.100.1",
    "203.0.113.1",
    "224.0.0.1",
    "239.255.255.255",
    "240.0.0.1",
    "255.255.255.255",
    "::",
    "::1",
    "fc00::1",
    "fd12:3456:789a::1",
    "fe80::1",
    "febf::1",
    "fec0::1",
    "ff02::1",
    "ff00::",
    "::ffff:127.0.0.1",
    "::ffff:10.1.2.3",
    "::ffff:8.8.8.8",
    "2002:7f00:1::1",
    "2002:0a00:1::1",
    "2001:0:4136:e378:8000:63bf:3fff:fdd2",
    "64:ff9b::7f00:1",
    "64:ff9b::a00:1",
    "64:ff9b:1::1",
    "100::1",
    "2001:db8::1",
]
PUBLIC = [
    "1.1.1.1",
    "8.8.8.8",
    "93.184.216.34",
    "104.16.0.1",
    "172.15.255.255",
    "172.32.0.1",
    "100.63.255.255",
    "100.128.0.1",
    "169.253.0.1",
    "192.0.3.1",
    "198.17.0.1",
    "198.20.0.1",
    "223.255.255.255",
    "2606:4700:4700::1111",
    "2a00:1450:4001:81c::200e",
    "2620:fe::fe",
]


@pytest.mark.parametrize("text", BLOCKED)
def test_non_public_addresses_are_forbidden(text: str) -> None:
    assert is_forbidden(ipaddress.ip_address(text)), text


@pytest.mark.parametrize("text", PUBLIC)
def test_public_addresses_are_allowed(text: str) -> None:
    assert not is_forbidden(ipaddress.ip_address(text)), text


def test_every_network_of_the_block_list_is_forbidden_at_both_ends() -> None:
    for network in guard._BLOCKED_NETWORKS:
        assert is_forbidden(network.network_address), network
        assert is_forbidden(network.broadcast_address), network


@given(
    network=st.sampled_from([n for n in guard._BLOCKED_NETWORKS if n.version == 4]),
    data=st.data(),
)
def test_any_address_in_a_blocked_ipv4_network_is_forbidden(
    network: Any, data: st.DataObject
) -> None:
    number = data.draw(st.integers(int(network.network_address), int(network.broadcast_address)))
    assert is_forbidden(ipaddress.IPv4Address(number))


@given(
    network=st.sampled_from([n for n in guard._BLOCKED_NETWORKS if n.version == 6]),
    data=st.data(),
)
def test_any_address_in_a_blocked_ipv6_network_is_forbidden(
    network: Any, data: st.DataObject
) -> None:
    low, high = int(network.network_address), int(network.broadcast_address)
    number = data.draw(st.integers(low, min(high, low + 2**64)))
    assert is_forbidden(ipaddress.IPv6Address(number))


@given(st.integers(0, 2**32 - 1))
def test_an_ipv4_mapped_address_is_never_allowed(number: int) -> None:
    assert is_forbidden(ipaddress.IPv6Address(f"::ffff:{ipaddress.IPv4Address(number)}"))


@given(st.integers(0, 2**32 - 1))
def test_a_nat64_address_takes_the_verdict_of_the_ipv4_inside(number: int) -> None:
    inner = ipaddress.IPv4Address(number)
    embedded = ipaddress.IPv6Address((0x0064FF9B << 96) | number)
    if is_forbidden(inner):
        assert is_forbidden(embedded)


@given(st.integers(0, 2**32 - 1))
def test_a_6to4_address_is_never_allowed(number: int) -> None:
    assert is_forbidden(ipaddress.IPv6Address((0x2002 << 112) | (number << 80) | 1))


async def test_a_public_answer_is_returned_in_order_without_duplicates(dns: Any) -> None:
    dns({"example.org": ["93.184.216.34", "2606:4700:4700::1111", "93.184.216.34"]})
    addresses = await resolve_public("example.org", 443)
    assert [str(a) for a in addresses] == ["93.184.216.34", "2606:4700:4700::1111"]


async def test_one_private_address_among_public_ones_blocks_the_host(dns: Any) -> None:
    dns({"rebind.example": ["93.184.216.34", "10.0.0.5"]})
    with pytest.raises(Blocked):
        await resolve_public("rebind.example", 443)


@pytest.mark.parametrize(
    "answer", ["127.0.0.1", "169.254.169.254", "100.64.0.9", "::1", "fd00::1", "::ffff:192.168.0.1"]
)
async def test_a_host_resolving_to_a_non_public_address_is_blocked(dns: Any, answer: str) -> None:
    dns({"internal.example": [answer]})
    with pytest.raises(Blocked):
        await resolve_public("internal.example", 80)


@pytest.mark.parametrize("port", sorted(ALLOWED_PORTS))
async def test_the_allowed_ports_pass(dns: Any, port: int) -> None:
    dns({"example.org": ["93.184.216.34"]})
    assert await resolve_public("example.org", port)


@pytest.mark.parametrize("port", [0, 21, 22, 25, 3306, 5432, 6379, 4222, 8081, 9200, 65535])
async def test_other_ports_are_blocked_before_any_lookup(dns: Any, port: int) -> None:
    asked = dns({"example.org": ["93.184.216.34"]})
    with pytest.raises(Blocked):
        await resolve_public("example.org", port)
    assert asked == []


@pytest.mark.parametrize(
    "host",
    [
        "localhost",
        "LOCALHOST",
        "localhost.",
        "app.localhost",
        "printer.local",
        "db.internal",
        "nas.lan",
        "x.home.arpa",
        "host.localdomain",
        "abc.onion",
        "",
    ],
)
async def test_local_names_are_blocked_without_a_lookup(dns: Any, host: str) -> None:
    asked = dns({})
    with pytest.raises(Blocked):
        await resolve_public(host, 80)
    assert asked == []


async def test_a_public_literal_needs_no_lookup(dns: Any) -> None:
    asked = dns({})
    assert [str(a) for a in await resolve_public("93.184.216.34", 443)] == ["93.184.216.34"]
    assert [str(a) for a in await resolve_public("[2606:4700:4700::1111]", 443)] == [
        "2606:4700:4700::1111"
    ]
    assert asked == []


@pytest.mark.parametrize(
    "literal",
    ["127.0.0.1", "10.1.1.1", "[::1]", "::1", "[fe80::1]", "169.254.169.254", "0.0.0.0"],  # noqa: S104
)
async def test_a_private_literal_is_blocked(dns: Any, literal: str) -> None:
    dns({})
    with pytest.raises(Blocked):
        await resolve_public(literal, 80)


@pytest.mark.parametrize("host", ["2130706433", "0x7f.0.0.1", "017700000001", "127.1"])
async def test_tricky_spellings_of_loopback_are_judged_by_what_they_resolve_to(
    dns: Any, host: str
) -> None:
    dns({host: ["127.0.0.1"]})
    with pytest.raises(Blocked):
        await resolve_public(host, 80)


async def test_a_name_that_does_not_exist_is_permanent(dns: Any) -> None:
    dns({})
    with pytest.raises(PermanentError):
        await resolve_public("nowhere.example", 443)


@pytest.mark.parametrize("code", [socket.EAI_AGAIN])
async def test_a_failing_name_server_is_transient(
    monkeypatch: pytest.MonkeyPatch, code: int
) -> None:
    async def lookup(name: str, port: int) -> list[Any]:
        raise socket.gaierror(code, "try again")

    monkeypatch.setattr(guard, "_lookup", lookup)
    with pytest.raises(TransientError):
        await resolve_public("example.org", 443)


async def test_a_name_server_that_hangs_is_transient(monkeypatch: pytest.MonkeyPatch) -> None:
    async def lookup(name: str, port: int) -> list[Any]:
        await asyncio.sleep(5)
        return []

    monkeypatch.setattr(guard, "_lookup", lookup)
    monkeypatch.setattr(guard, "DNS_TIMEOUT", 0.05)
    with pytest.raises(TransientError):
        await resolve_public("example.org", 443)


async def test_an_empty_answer_is_permanent(monkeypatch: pytest.MonkeyPatch) -> None:
    async def lookup(name: str, port: int) -> list[Any]:
        return []

    monkeypatch.setattr(guard, "_lookup", lookup)
    with pytest.raises(PermanentError):
        await resolve_public("example.org", 443)


async def test_an_answer_that_is_not_an_address_is_blocked(monkeypatch: pytest.MonkeyPatch) -> None:
    async def lookup(name: str, port: int) -> list[Any]:
        return [(socket.AF_INET, socket.SOCK_STREAM, 0, "", ("not-an-ip", port))]

    monkeypatch.setattr(guard, "_lookup", lookup)
    with pytest.raises(Blocked):
        await resolve_public("example.org", 443)


async def test_a_scoped_link_local_literal_is_blocked(dns: Any) -> None:
    dns({"scoped.example": ["fe80::1%eth0"]})
    with pytest.raises(Blocked):
        await resolve_public("scoped.example", 80)
