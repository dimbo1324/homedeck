import json
from typing import Any

import httpx
import pytest
from common_helpers import WITH_LOCAL, Recorder, captured_logs

from homedeck_common import llm as llm_module
from homedeck_common.llm import ChatMessage, ChatRequest, LlmClient, LlmError, strip_fence
from homedeck_common.privacy import CheckedAlias, ModelAlias
from homedeck_common.secrets import SecretStr

SMART = CheckedAlias.without_chat_data(ModelAlias.SMART)
LOCAL = CheckedAlias.without_chat_data(ModelAlias.SMART_LOCAL, WITH_LOCAL)
URL = "http://litellm:4000"


def completion(content: str | None = "hi", **extra: Any) -> dict[str, Any]:
    return {
        "model": "gemini/flash",
        "choices": [
            {
                "message": {"role": "assistant", "content": content, **extra},
                "finish_reason": "stop",
            }
        ],
        "usage": {"prompt_tokens": 11, "completion_tokens": 4},
    }


@pytest.fixture
async def client():
    instance = LlmClient(URL + "/", SecretStr("sk-test"))
    yield instance
    await instance.aclose()


def body_of(recorder: Recorder) -> dict[str, Any]:
    return json.loads(recorder.last.content)


class TestChat:
    async def test_the_request_names_the_alias_and_carries_the_key(
        self, client: LlmClient, http: Recorder
    ) -> None:
        http.add(json=completion())
        response = await client.chat(
            SMART, ChatRequest([ChatMessage.system("s"), ChatMessage.user("u")])
        )
        request = http.last
        assert str(request.url) == f"{URL}/v1/chat/completions"
        assert request.headers["authorization"] == "Bearer sk-test"
        assert body_of(http) == {
            "model": "smart",
            "messages": [{"role": "system", "content": "s"}, {"role": "user", "content": "u"}],
        }
        assert response.text == "hi"
        assert response.model == "gemini/flash"
        assert (response.prompt_tokens, response.completion_tokens) == (11, 4)
        assert response.finish_reason == "stop"
        assert response.elapsed >= 0

    async def test_the_local_alias_is_what_goes_on_the_wire(
        self, client: LlmClient, http: Recorder
    ) -> None:
        http.add(json=completion())
        await client.chat(LOCAL, ChatRequest([ChatMessage.user("u")]))
        assert body_of(http)["model"] == "smart-local"

    async def test_options_are_sent_only_when_set(self, client: LlmClient, http: Recorder) -> None:
        http.add(json=completion())
        tools = [{"type": "function", "function": {"name": "f"}}]
        request = ChatRequest(
            [ChatMessage.user("u")],
            tools=tools,
            temperature=0.2,
            max_tokens=50,
            json_mode=True,
            tags=["digest", "weekly"],
        )
        await client.chat(SMART, request)
        body = body_of(http)
        assert body["tools"] == tools
        assert body["tool_choice"] == "auto"
        assert body["temperature"] == 0.2
        assert body["max_tokens"] == 50
        assert body["response_format"] == {"type": "json_object"}
        assert body["metadata"] == {"tags": ["digest", "weekly"]}

    async def test_tool_messages_keep_their_fields(self, client: LlmClient, http: Recorder) -> None:
        http.add(json=completion())
        messages = [
            ChatMessage("assistant", None, tool_calls=[{"id": "1"}]),
            ChatMessage("tool", "result", tool_call_id="1"),
        ]
        await client.chat(SMART, ChatRequest(messages))
        assert body_of(http)["messages"] == [
            {"role": "assistant", "tool_calls": [{"id": "1"}]},
            {"role": "tool", "content": "result", "tool_call_id": "1"},
        ]

    async def test_tool_calls_come_back(self, client: LlmClient, http: Recorder) -> None:
        http.add(json=completion(None, tool_calls=[{"id": "c1"}]))
        response = await client.chat(SMART, ChatRequest([ChatMessage.user("u")]))
        assert response.message.tool_calls == [{"id": "c1"}]
        assert response.text == ""

    async def test_missing_usage_is_estimated_and_marked(
        self, client: LlmClient, http: Recorder
    ) -> None:
        http.add(json={"choices": [{"message": {"content": "x"}}]})
        response = await client.chat(SMART, ChatRequest([ChatMessage.user("u")]))
        assert (response.prompt_tokens, response.completion_tokens, response.model) == (1, 1, "")
        assert response.estimated

    async def test_a_non_checked_alias_is_a_type_error_and_sends_nothing(
        self, client: LlmClient
    ) -> None:
        with pytest.raises(TypeError):
            await client.chat("smart", ChatRequest([ChatMessage.user("u")]))  # pyright: ignore[reportArgumentType]
        with pytest.raises(TypeError):
            await client.chat(ModelAlias.SMART, ChatRequest([ChatMessage.user("u")]))  # pyright: ignore[reportArgumentType]

    async def test_a_bad_status_is_an_error_naming_the_alias_but_no_body(
        self, client: LlmClient, http: Recorder
    ) -> None:
        http.add(500, json={"error": "the prompt was: SECRET PROMPT"})
        with pytest.raises(LlmError) as raised:
            await client.chat(SMART, ChatRequest([ChatMessage.user("SECRET PROMPT")]))
        assert "500" in str(raised.value)
        assert "smart" in str(raised.value)
        assert "SECRET" not in str(raised.value)

    @pytest.mark.parametrize(
        ("error", "text"),
        [
            (httpx.ReadTimeout("t"), "in time"),
            (httpx.ConnectError("c"), "not reachable"),
            (httpx.ReadError("r"), "transport"),
        ],
    )
    async def test_transport_failures(
        self, client: LlmClient, http: Recorder, error: Exception, text: str
    ) -> None:
        http.fail(error)
        with pytest.raises(LlmError, match=text):
            await client.chat(SMART, ChatRequest([ChatMessage.user("u")]))

    @pytest.mark.parametrize("content", [b"not json", b'{"choices": []}', b'{"nope": 1}'])
    async def test_unusable_answers(
        self, client: LlmClient, http: Recorder, content: bytes
    ) -> None:
        http.add(200, content=content)
        with pytest.raises(LlmError):
            await client.chat(SMART, ChatRequest([ChatMessage.user("u")]))

    async def test_the_prompt_and_the_answer_are_never_logged(
        self, client: LlmClient, http: Recorder, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        http.add(json=completion("ANSWER-TEXT"))
        with captured_logs(monkeypatch, llm_module) as entries:
            await client.chat(SMART, ChatRequest([ChatMessage.user("PROMPT-TEXT")]))
        assert len(entries) == 1
        event = entries[0]
        assert (event["event"], event["alias"], event["model"]) == (
            "model call",
            "smart",
            "gemini/flash",
        )
        assert (event["prompt_tokens"], event["completion_tokens"]) == (11, 4)
        assert "PROMPT-TEXT" not in str(entries)
        assert "ANSWER-TEXT" not in str(entries)
        assert "sk-test" not in str(entries)


class TestChatJson:
    async def test_it_forces_json_mode_and_returns_the_object_and_the_response(
        self, client: LlmClient, http: Recorder
    ) -> None:
        http.add(json=completion('{"a": 1}'))
        value, response = await client.chat_json(SMART, ChatRequest([ChatMessage.user("u")]))
        assert value == {"a": 1}
        assert response.text == '{"a": 1}'
        assert body_of(http)["response_format"] == {"type": "json_object"}

    async def test_a_fenced_object_is_accepted(self, client: LlmClient, http: Recorder) -> None:
        http.add(json=completion('```json\n{"a": [1, 2]}\n```'))
        value, _ = await client.chat_json(SMART, ChatRequest([ChatMessage.user("u")]))
        assert value == {"a": [1, 2]}

    @pytest.mark.parametrize(
        "answer", ["not json at all", "[1, 2]", '"text"', "```json\n{broken\n```"]
    )
    async def test_anything_else_is_an_error(
        self, client: LlmClient, http: Recorder, answer: str
    ) -> None:
        http.add(json=completion(answer))
        with pytest.raises(LlmError):
            await client.chat_json(SMART, ChatRequest([ChatMessage.user("u")]))


class TestStripFence:
    @pytest.mark.parametrize(
        ("text", "expected"),
        [
            ('{"a":1}', '{"a":1}'),
            ('  {"a":1}  ', '{"a":1}'),
            ('```json\n{"a":1}\n```', '{"a":1}'),
            ('```\n{"a":1}\n```', '{"a":1}'),
            ('```{"a":1}```', '{"a":1}'),
            ("", ""),
        ],
    )
    def test_table(self, text: str, expected: str) -> None:
        assert strip_fence(text) == expected


def test_messages_have_role_helpers() -> None:
    assert ChatMessage.system("a").to_wire() == {"role": "system", "content": "a"}
    assert ChatMessage.user("a").role == "user"
    assert ChatMessage.user("a", []).to_wire() == {"role": "user", "content": "a"}
    assert ChatMessage.user("a", ["data:x", "data:y"]).to_wire() == {
        "role": "user",
        "content": [
            {"type": "text", "text": "a"},
            {"type": "image_url", "image_url": {"url": "data:x"}},
            {"type": "image_url", "image_url": {"url": "data:y"}},
        ],
    }
    assert ChatMessage.assistant("a").role == "assistant"
