# pyright: basic
import json
from typing import Any, cast

import httpx
import pytest
import respx

from homedeck_common.llm import ChatMessage, ChatResponse, LlmClient, LlmError
from homedeck_common.privacy import CheckedAlias, ModelAlias
from homedeck_common.secrets import SecretStr
from homedeck_vision import describe
from homedeck_vision.describe import Describer, MultimodalMessage

pytestmark = pytest.mark.usefixtures("with_local_model")


class CountingLookup:
    """A lookup that says every chat is `local_only`, and counts how often it is asked."""

    def __init__(self) -> None:
        self.asked = 0

    async def any_local_only(self, chat_ids: Any) -> bool:
        self.asked += 1
        return True

    async def any_local_only_anywhere(self) -> bool:
        self.asked += 1
        return True


class FakeLlm:
    def __init__(self, text: str = "a cat", model: str = "gemma-3-4b") -> None:
        self.text, self.model = text, model
        self.requests: list[tuple[CheckedAlias, Any]] = []
        self.error: Exception | None = None

    async def chat_degrading(
        self, alias: CheckedAlias, request: Any, local_model: bool
    ) -> tuple[ChatResponse, CheckedAlias]:
        return await self.chat(alias, request), alias

    async def chat(self, alias: CheckedAlias, request: Any) -> ChatResponse:
        self.requests.append((alias, request))
        if self.error:
            raise self.error
        return ChatResponse(
            message=ChatMessage(role="assistant", content=self.text),
            model=self.model,
            finish_reason="stop",
            prompt_tokens=1,
            completion_tokens=1,
            elapsed=0.1,
        )


async def test_the_alias_is_always_local_small_and_the_lookup_is_never_needed() -> None:
    llm, lookup = FakeLlm(), CountingLookup()
    await Describer(cast("LlmClient", llm), lookup).describe(-1001, ["data:image/jpeg;base64,AAA"])
    alias, _ = llm.requests[0]
    assert isinstance(alias, CheckedAlias)
    assert alias.alias is ModelAlias.LOCAL_SMALL
    assert alias.value == "local-small"
    assert lookup.asked == 0, "a local alias needs no per-chat check"


async def test_the_picture_goes_as_an_openai_style_multimodal_message() -> None:
    llm = FakeLlm()
    await Describer(cast("LlmClient", llm), CountingLookup()).describe(
        -1001, ["data:image/jpeg;base64,AAA"]
    )
    _, request = llm.requests[0]
    wire = request.messages[0].to_wire()
    assert wire["role"] == "user"
    assert wire["content"][0] == {"type": "text", "text": describe.PROMPT}
    assert wire["content"][1] == {
        "type": "image_url",
        "image_url": {"url": "data:image/jpeg;base64,AAA"},
    }
    assert (request.max_tokens, request.temperature, request.tags) == (300, 0.2, ["vision"])


def test_the_prompt_is_the_one_the_spec_gives() -> None:
    assert describe.PROMPT == "Опиши для поиска, по-русски, до 80 слов, перечисли текст и объекты."


async def test_an_album_is_one_call_with_every_picture_and_the_album_prompt() -> None:
    llm = FakeLlm()
    await Describer(cast("LlmClient", llm), CountingLookup()).describe(-1001, ["u1", "u2", "u3"])
    content = llm.requests[0][1].messages[0].to_wire()["content"]
    assert content[0]["text"] == describe.ALBUM_PROMPT
    assert [part["image_url"]["url"] for part in content[1:]] == ["u1", "u2", "u3"]
    assert len(llm.requests) == 1


async def test_the_answer_is_trimmed_clipped_and_named_by_the_model() -> None:
    llm = FakeLlm(text="  " + "я" * 5000 + "\x00  ", model="gemma")
    result = await Describer(cast("LlmClient", llm), CountingLookup()).describe(-1001, ["u"])
    assert result is not None
    assert len(result.text) == describe.MAX_DESCRIPTION_CHARS
    assert "\x00" not in result.text
    assert result.model == "gemma"


async def test_an_empty_answer_is_no_description_and_a_missing_model_name_uses_the_alias() -> None:
    assert (
        await Describer(cast("LlmClient", FakeLlm(text="  \n")), CountingLookup()).describe(
            -1001, ["u"]
        )
        is None
    )
    result = await Describer(cast("LlmClient", FakeLlm(model="")), CountingLookup()).describe(
        -1001, ["u"]
    )
    assert result is not None
    assert result.model == "local-small"


async def test_a_gateway_error_is_passed_up_for_the_caller_to_retry() -> None:
    llm = FakeLlm()
    llm.error = LlmError("LiteLLM is not reachable")
    with pytest.raises(LlmError):
        await Describer(cast("LlmClient", llm), CountingLookup()).describe(-1001, ["u"])


def test_a_multimodal_message_is_still_a_chat_message_and_serialises_its_parts() -> None:
    message = MultimodalMessage(role="user", parts=({"type": "text", "text": "hi"},))
    assert isinstance(message, ChatMessage)
    assert message.to_wire() == {"role": "user", "content": [{"type": "text", "text": "hi"}]}


@respx.mock
async def test_through_the_real_client_the_request_reaches_litellm_as_local_small() -> None:
    route = respx.post("http://litellm:4000/v1/chat/completions").mock(
        return_value=httpx.Response(
            200,
            json={
                "model": "ollama/gemma3:4b",
                "choices": [
                    {
                        "message": {"role": "assistant", "content": "a red bicycle"},
                        "finish_reason": "stop",
                    }
                ],
                "usage": {"prompt_tokens": 5, "completion_tokens": 3},
            },
        )
    )
    client = LlmClient("http://litellm:4000", SecretStr("test-key"))
    try:
        result = await Describer(client, CountingLookup()).describe(
            -1001, ["data:image/jpeg;base64,AAA"]
        )
    finally:
        await client.aclose()
    assert result is not None
    assert result.text == "a red bicycle"
    body = json.loads(route.calls[0].request.content)
    assert body["model"] == "local-small"
    assert body["messages"][0]["content"][1]["image_url"]["url"] == "data:image/jpeg;base64,AAA"
    assert route.calls[0].request.headers["authorization"] == "Bearer test-key"


@respx.mock
async def test_a_down_gateway_is_an_llm_error() -> None:
    respx.post("http://litellm:4000/v1/chat/completions").mock(
        side_effect=httpx.ConnectError("refused")
    )
    client = LlmClient("http://litellm:4000", SecretStr("k"))
    try:
        with pytest.raises(LlmError):
            await Describer(client, CountingLookup()).describe(-1001, ["u"])
    finally:
        await client.aclose()
