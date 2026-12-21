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
from homedeck_common.spending import (
    RefusalError,
    ReplyFacts,
    Spending,
    estimate_completion_tokens,
    estimate_prompt_tokens,
)

log = get_logger(__name__)

CONNECT_TIMEOUT = 10.0
HEADER_FALLBACKS = "x-litellm-attempted-fallbacks"


class LlmError(CommonError):
    """The gateway did not give a usable answer. Carries no prompt and no answer text."""


class SpendingRefusedError(LlmError):
    """The spending guard refused a paid call before anything was sent; `refusal` says why.
    The caller steps down (`LlmClient.chat_degrading`) or reports the step as skipped."""

    def __init__(self, refusal: RefusalError) -> None:
        super().__init__(str(refusal))
        self.refusal = refusal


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
    #: The tokens are an estimate: the gateway sent no usage block.
    estimated: bool = False
    #: How many other models LiteLLM tried before this one answered; 0 when it did not say.
    fallbacks: int = 0

    @property
    def text(self) -> str:
        return self.message.content or ""


class LlmClient:
    def __init__(
        self,
        base_url: str,
        key: SecretStr,
        timeout: float = 120.0,
        spending: Spending | None = None,
    ) -> None:
        self._base_url = base_url.rstrip("/")
        self._key = key
        self._spending = spending
        self._http = httpx.AsyncClient(
            timeout=httpx.Timeout(timeout, connect=CONNECT_TIMEOUT), follow_redirects=False
        )

    async def aclose(self) -> None:
        await self._http.aclose()

    async def chat(self, alias: CheckedAlias, request: ChatRequest) -> ChatResponse:
        if not isinstance(alias, CheckedAlias):  # pyright: ignore[reportUnnecessaryIsInstance]
            raise TypeError("a model call needs a CheckedAlias from privacy.check()")
        if self._spending is not None:
            try:
                await self._spending.admit(alias.alias)
            except RefusalError as refusal:
                raise SpendingRefusedError(refusal) from refusal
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
            if self._spending is not None:
                await self._spending.record_failure(alias.alias, response.status_code)
            raise LlmError(f"LiteLLM answered {response.status_code} for alias {alias.value}")
        try:
            wire = _Wire.model_validate_json(response.content)
        except ValidationError as error:
            raise LlmError("an unreadable answer from LiteLLM") from error
        if not wire.choices:
            raise LlmError("an answer without choices")
        choice = wire.choices[0]
        elapsed = time.monotonic() - started
        message = ChatMessage(
            role=choice.message.role,
            content=choice.message.content,
            tool_calls=choice.message.tool_calls,
            tool_call_id=None,
        )
        estimated = wire.usage is None
        if wire.usage is None:
            prompt_tokens = estimate_prompt_tokens(request.messages, request.tools)
            completion_tokens = estimate_completion_tokens(message)
        else:
            prompt_tokens = wire.usage.prompt_tokens
            completion_tokens = wire.usage.completion_tokens
        fallbacks = _fallbacks_of(response)
        log.info(
            "model call",
            alias=alias.value,
            model=wire.model,
            prompt_tokens=prompt_tokens,
            completion_tokens=completion_tokens,
            estimated=estimated,
            fallbacks=fallbacks,
            elapsed_ms=int(elapsed * 1000),
        )
        if self._spending is not None:
            await self._spending.record_reply(
                alias.alias,
                ReplyFacts(wire.model, prompt_tokens, completion_tokens, estimated, fallbacks),
            )
        return ChatResponse(
            message=message,
            model=wire.model,
            finish_reason=choice.finish_reason,
            prompt_tokens=prompt_tokens,
            completion_tokens=completion_tokens,
            elapsed=elapsed,
            estimated=estimated,
            fallbacks=fallbacks,
        )

    async def chat_degrading(
        self, alias: CheckedAlias, request: ChatRequest, local_model: bool
    ) -> tuple[ChatResponse, CheckedAlias]:
        """`chat()` that, when the guard refuses a paid alias, asks the one below it
        (`CheckedAlias.degraded_for`). The alias that really answered comes back with the reply.
        When that one is refused too, or there is none, the refusal is raised, for the caller to
        report the step as skipped."""
        try:
            return await self.chat(alias, request), alias
        except SpendingRefusedError:
            twin = alias.degraded_for(local_model)
            if twin is None:
                raise
            log.info(
                "a refused paid call stepped down to another model",
                alias_from=alias.value,
                alias_to=twin.value,
            )
            return await self.chat(twin, request), twin

    async def chat_json(
        self, alias: CheckedAlias, request: ChatRequest
    ) -> tuple[dict[str, Any], ChatResponse]:
        """A one-shot completion expected to return a JSON object. A reply that wraps the
        object in a Markdown fence is accepted; anything else is an error."""
        request.json_mode = True
        response = await self.chat(alias, request)
        return _json_object(response), response

    async def chat_json_degrading(
        self, alias: CheckedAlias, request: ChatRequest, local_model: bool
    ) -> tuple[dict[str, Any], ChatResponse]:
        """`chat_json()` with the step down of `chat_degrading()`."""
        request.json_mode = True
        response, _ = await self.chat_degrading(alias, request, local_model)
        return _json_object(response), response


def _json_object(response: ChatResponse) -> dict[str, Any]:
    try:
        value = json.loads(strip_fence(response.text))
    except ValueError as error:
        raise LlmError("the model's JSON did not parse") from error
    if not isinstance(value, dict):
        raise LlmError("the model's JSON is not an object")
    return value  # pyright: ignore[reportUnknownVariableType]


def _fallbacks_of(response: httpx.Response) -> int:
    raw = response.headers.get(HEADER_FALLBACKS, "").strip()
    return int(raw) if raw.isdigit() else 0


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
