"""The SSRF guard (spec F-LN-5): which addresses the linker may talk to, and the resolution
that proves it.

An address is refused unless it is public. `ipaddress`' `is_global` is the base, with explicit
networks added so that a change in the standard library's tables cannot open a hole, and IPv6
addresses that carry an IPv4 one are judged by the IPv4 inside.
"""

import asyncio
import ipaddress
import socket
from typing import Any, Final

from homedeck_linker.errors import Blocked, PermanentError, TransientError

type Address = ipaddress.IPv4Address | ipaddress.IPv6Address

ALLOWED_PORTS: Final = frozenset({80, 443, 8080, 8443})
DNS_TIMEOUT: Final = 5.0

_BLOCKED_NETWORKS: Final = tuple(
    ipaddress.ip_network(text)
    for text in (
        "0.0.0.0/8",
        "10.0.0.0/8",
        "100.64.0.0/10",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "172.16.0.0/12",
        "192.0.0.0/24",
        "192.0.2.0/24",
        "192.88.99.0/24",
        "192.168.0.0/16",
        "198.18.0.0/15",
        "198.51.100.0/24",
        "203.0.113.0/24",
        "224.0.0.0/4",
        "240.0.0.0/4",
        "255.255.255.255/32",
        "::/128",
        "::1/128",
        "64:ff9b:1::/48",
        "100::/64",
        "2001:db8::/32",
        "fc00::/7",
        "fe80::/10",
        "fec0::/10",
        "ff00::/8",
    )
)
_LOCAL_SUFFIXES: Final = (
    ".localhost",
    ".local",
    ".internal",
    ".lan",
    ".home.arpa",
    ".localdomain",
    ".onion",
)
_NAT64: Final = ipaddress.ip_network("64:ff9b::/96")


def is_forbidden(address: Address) -> bool:
    """True for anything that is not a public unicast address.

    IPv4-mapped, 6to4 and Teredo addresses have no business in an answer to a web request and
    are refused outright; a NAT64 address is judged by the IPv4 address inside it.
    """
    if isinstance(address, ipaddress.IPv6Address):
        if (
            address.ipv4_mapped is not None
            or address.sixtofour is not None
            or address.teredo is not None
        ):
            return True
        if address in _NAT64:
            return is_forbidden(ipaddress.IPv4Address(int(address) & 0xFFFFFFFF))
    if (
        address.is_private
        or address.is_loopback
        or address.is_link_local
        or address.is_multicast
        or address.is_reserved
        or address.is_unspecified
        or not address.is_global
    ):
        return True
    return any(
        address in network for network in _BLOCKED_NETWORKS if network.version == address.version
    )


def _literal(host: str) -> Address | None:
    text = host[1:-1] if host.startswith("[") and host.endswith("]") else host
    try:
        return ipaddress.ip_address(text.split("%", 1)[0])
    except ValueError:
        return None


async def _lookup(name: str, port: int) -> list[tuple[Any, ...]]:
    return await asyncio.get_running_loop().getaddrinfo(
        name, port, type=socket.SOCK_STREAM, proto=socket.IPPROTO_TCP
    )


async def resolve_public(host: str, port: int) -> list[Address]:
    """The addresses of `host`, all of which are public; raises `Blocked` if any is not.

    The caller connects to one of the returned addresses and nowhere else, so the answer that
    was checked is the answer that is used.
    """
    if port not in ALLOWED_PORTS:
        raise Blocked("the port is not allowed")
    literal = _literal(host)
    if literal is not None:
        if is_forbidden(literal):
            raise Blocked("the address is not public")
        return [literal]
    name = host.lower().rstrip(".")
    if not name or name == "localhost" or name.endswith(_LOCAL_SUFFIXES):
        raise Blocked("the host name is local")
    try:
        infos = await asyncio.wait_for(_lookup(name, port), timeout=DNS_TIMEOUT)
    except TimeoutError as error:
        raise TransientError("the name server did not answer") from error
    except socket.gaierror as error:
        if error.errno in {socket.EAI_AGAIN, getattr(socket, "EAI_SYSTEM", -99)}:
            raise TransientError("the name server failed") from error
        raise PermanentError("the host name does not resolve") from error
    addresses: list[Address] = []
    for info in infos:
        candidate = _literal(str(info[4][0]))
        if candidate is None:
            raise Blocked("the name resolved to something that is not an address")
        if candidate not in addresses:
            addresses.append(candidate)
    if not addresses:
        raise PermanentError("the host name does not resolve")
    if any(is_forbidden(address) for address in addresses):
        raise Blocked("the host resolves to a non-public address")
    return addresses
