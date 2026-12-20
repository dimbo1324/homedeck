"""Valkey keys (spec §5.5), named in one place so that two services never disagree about one
entry (`cache_keys.rs`). Durations are seconds."""

from typing import Final

EMBEDDING_TTL: Final = 90 * 24 * 3600
CONFIRMATION_TTL: Final = 60
COLLECTOR_STATUS: Final = "collector:status"
COLLECTOR_STATUS_TTL: Final = 3600


def embedding(model: str, text_sha256: str) -> str:
    """`emb:<model>:<sha256(normalised text)>`, 90 days. Written by the enricher."""
    return f"emb:{model}:{text_sha256}"


def search(request_sha256: str) -> str:
    """`search:<sha256(query + filters)>`, 60 seconds. Written by the agent."""
    return f"search:{request_sha256}"


def confirmation(token: str) -> str:
    """A pending confirmation of a dangerous action, 60 seconds. Written by the bot."""
    return f"confirm:{token}"
