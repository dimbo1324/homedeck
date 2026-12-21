"""The one door to a language model: LiteLLM's OpenAI-compatible endpoint (`llm.rs`, spec
F-LLM-1). Every call names a `CheckedAlias`. Retries and the fallback chain between providers
are LiteLLM's; this client makes one attempt with a timeout. Prompts and answers are never
logged; only the alias, the token counts and the time are."""

from __future__ import annotations

import json
import time
from collections.abc import Sequence
from dataclasses import dataclass, field
from typing import Any

import httpx
from pydantic import BaseModel, ValidationError

from homedeck_common.errors import CommonError
from homedeck_common.logging import get_logger
from homedeck_common.privacy import CheckedAlias
from homedeck_common.secrets import SecretStr

log = get_logger(__name__)

CONNECT_TIMEOUT = 10.0


class LlmError(CommonError):
    """The gateway did not give a usable answer. Carries no prompt and no answer text."""


@dataclass(frozen=True, slots=True)
class ChatMessage:
    """`images` (data URLs) go after the text, in the OpenAI form of a multimodal message."""

    role: str
    content: str | None = None
    tool_calls: list[dict[str, Any]] | None = None
    tool_call_id: str | None = None
    images: tuple[str, ...] = ()

    @classmethod
    def system(cls, text: str) -> ChatMessage:
        return cls("system", text)

    @classmethod
    def user(cls, text: str, images: Sequence[str] = ()) -> ChatMessage:
        return cls("user", text, images=tuple(images))

    @classmethod
    def assistant(cls, text: str) -> ChatMessage:
        return cls("assistant", text)

    def to_wire(self) -> dict[str, Any]:
        wire: dict[str, Any] = {"role": self.role}
        if self.images:
            text = [] if self.content is None else [{"type": "text", "text": self.content}]
            pictures = [{"type": "image_url", "image_url": {"url": url}} for url in self.images]
            wire["content"] = [*text, *pictures]
        elif self.content is not None:
            wire["content"] = self.content
        if self.tool_calls is not None:
            wire["tool_calls"] = self.tool_calls
        if self.tool_call_id is not None:
            wire["tool_call_id"] = self.tool_call_id
        return wire


@dataclass(slots=True)
class ChatRequest:
    messages: list[ChatMessage]
    tools: list[dict[str, Any]] = field(default_factory=list[dict[str, Any]])
    temperature: float | None = None
    max_tokens: int | None = None
    json_mode: bool = False
    tags: list[str] = field(default_factory=list[str])


@dataclass(frozen=True, slots=True)
class ChatResponse:
    message: ChatMessage
    model: str
    finish_reason: str | None
    prompt_tokens: int
    completion_tokens: int
    elapsed: float

    @property
    def text(self) -> str:
        return self.message.content or ""


class LlmClient:
    def __init__(self, base_url: str, key: SecretStr, timeout: float = 120.0) -> None:
        self._base_url = base_url.rstrip("/")
        self._key = key
        self._http = httpx.AsyncClient(
            timeout=httpx.Timeout(timeout, connect=CONNECT_TIMEOUT), follow_redirects=False
        )

    async def aclose(self) -> None:
        await self._http.aclose()

    async def chat(self, alias: CheckedAlias, request: ChatRequest) -> ChatResponse:
        if not isinstance(alias, CheckedAlias):  # pyright: ignore[reportUnnecessaryIsInstance]
            raise TypeError("a model call needs a CheckedAlias from privacy.check()")
        body: dict[str, Any] = {
            "model": alias.value,
            "messages": [message.to_wire() for message in request.messages],
        }
        if request.tools:
            body["tools"] = request.tools
            body["tool_choice"] = "auto"
        if request.temperature is not None:
            body["temperature"] = request.temperature
        if request.max_tokens is not None:
            body["max_tokens"] = request.max_tokens
        if request.json_mode:
            body["response_format"] = {"type": "json_object"}
        if request.tags:
            body["metadata"] = {"tags": request.tags}

        started = time.monotonic()
        try:
            response = await self._http.post(
                f"{self._base_url}/v1/chat/completions",
                json=body,
                headers={"Authorization": f"Bearer {self._key.expose()}"},
            )
        except httpx.TimeoutException as error:
            raise LlmError("LiteLLM did not answer in time") from error
        except httpx.ConnectError as error:
            raise LlmError("LiteLLM is not reachable") from error
        except httpx.HTTPError as error:
            raise LlmError("transport error talking to LiteLLM") from error
        if not response.is_success:
            raise LlmError(f"LiteLLM answered {response.status_code} for alias {alias.value}")
        try:
            wire = _Wire.model_validate_json(response.content)
        except ValidationError as error:
            raise LlmError("an unreadable answer from LiteLLM") from error
        if not wire.choices:
            raise LlmError("an answer without choices")
        choice = wire.choices[0]
        elapsed = time.monotonic() - started
        usage = wire.usage or _Usage()
        log.info(
            "model call",
            alias=alias.value,
            model=wire.model,
            prompt_tokens=usage.prompt_tokens,
            completion_tokens=usage.completion_tokens,
            elapsed_ms=int(elapsed * 1000),
        )
        return ChatResponse(
            message=ChatMessage(
                role=choice.message.role,
                content=choice.message.content,
                tool_calls=choice.message.tool_calls,
                tool_call_id=None,
            ),
            model=wire.model,
            finish_reason=choice.finish_reason,
            prompt_tokens=usage.prompt_tokens,
            completion_tokens=usage.completion_tokens,
            elapsed=elapsed,
        )

    async def chat_json(
        self, alias: CheckedAlias, request: ChatRequest
    ) -> tuple[dict[str, Any], ChatResponse]:
        """A one-shot completion expected to return a JSON object. A reply that wraps the
        object in a Markdown fence is accepted; anything else is an error."""
        request.json_mode = True
        response = await self.chat(alias, request)
        try:
            value = json.loads(strip_fence(response.text))
        except ValueError as error:
            raise LlmError("the model's JSON did not parse") from error
        if not isinstance(value, dict):
            raise LlmError("the model's JSON is not an object")
        return value, response  # pyright: ignore[reportUnknownVariableType]


def strip_fence(text: str) -> str:
    trimmed = text.strip()
    if not trimmed.startswith("```"):
        return trimmed
    inner = trimmed.removeprefix("```")
    inner = inner.removeprefix("json")
    return inner.removesuffix("```").strip()


class _Usage(BaseModel):
    prompt_tokens: int = 0
    completion_tokens: int = 0


class _WireMessage(BaseModel):
    role: str = "assistant"
    content: str | None = None
    tool_calls: list[dict[str, Any]] | None = None


class _Choice(BaseModel):
    message: _WireMessage
    finish_reason: str | None = None


class _Wire(BaseModel):
    model: str = ""
    choices: list[_Choice]
    usage: _Usage | None = None
