"""The picture model (spec F-VI-2, §6.3 level 3): a description of one photo or one album,
for search, through LiteLLM's `local-small` alias.

`privacy.check` is asked for the alias with the chat in scope: a machine with a local model
keeps it local; without one the alias becomes its cloud twin `small` for a chat that may go to
the cloud, and `LocalModelUnavailableError` is raised for a `local_only` chat (the caller says
so and goes on without a description). The picture goes as a data URL in an OpenAI-style
multimodal message.
`ChatMessage.content` of `homedeck_common.llm` is a plain string, so the multimodal message
is a subclass that serialises its parts; `LlmClient` only calls `to_wire()`.
"""

from dataclasses import dataclass
from typing import Any

from homedeck_common.llm import ChatMessage, ChatRequest, LlmClient
from homedeck_common.privacy import (
    LocalOnlyLookup,
    ModelAlias,
    Scope,
    check,
    local_model_available,
)

PROMPT = "Опиши для поиска, по-русски, до 80 слов, перечисли текст и объекты."
ALBUM_PROMPT = PROMPT + " Это несколько фотографий одного альбома: опиши их вместе."
MAX_DESCRIPTION_CHARS = 2000
MAX_TOKENS = 300
TEMPERATURE = 0.2
#: The name stored when a description was made by an earlier run and is only reused.
SHARED_MODEL = "local-small"


@dataclass(frozen=True, slots=True)
class MultimodalMessage(ChatMessage):
    parts: tuple[dict[str, Any], ...] = ()

    def to_wire(self) -> dict[str, Any]:
        return {"role": self.role, "content": list(self.parts)}


@dataclass(frozen=True, slots=True)
class Description:
    text: str
    model: str


class Describer:
    def __init__(self, llm: LlmClient, lookup: LocalOnlyLookup) -> None:
        self._llm = llm
        self._lookup = lookup

    async def describe(self, chat_id: int, images: list[str]) -> Description | None:
        """A description of the pictures (data URLs), or `None` when the model said nothing
        usable. Raises `LlmError` when the gateway fails. The caller holds the GPU lock."""
        alias = await check(ModelAlias.LOCAL_SMALL, Scope.chats([chat_id]), self._lookup)
        prompt = ALBUM_PROMPT if len(images) > 1 else PROMPT
        parts: list[dict[str, Any]] = [{"type": "text", "text": prompt}]
        parts.extend({"type": "image_url", "image_url": {"url": url}} for url in images)
        request = ChatRequest(
            messages=[MultimodalMessage(role="user", parts=tuple(parts))],
            temperature=TEMPERATURE,
            max_tokens=MAX_TOKENS,
            tags=["vision"],
        )
        response, _ = await self._llm.chat_degrading(alias, request, local_model_available())
        text = response.text.replace("\x00", "").strip()[:MAX_DESCRIPTION_CHARS]
        if not text:
            return None
        return Description(text, response.model or alias.value)
