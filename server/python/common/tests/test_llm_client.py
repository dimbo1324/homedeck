import json
from zoneinfo import ZoneInfo

import httpx
import pytest
import respx
import structlog
from common_helpers import WITH_LOCAL, MemoryLedger

from homedeck_common.llm import (
    ChatMessage,
    ChatRequest,
    LlmClient,
    LlmError,
    SpendingRefusedError,
    strip_fence,
)
from homedeck_common.privacy import CheckedAlias, ModelAlias
from homedeck_common.secrets import SecretStr
from homedeck_common.settings import SpendingConfig
from homedeck_common.spending import ChainOutcome, Spending

URL = "http://litellm.test/v1/chat/completions"
SECRET_PROMPT = "ультраличное сообщение номер 12345"


def reply(content: str, model: str = "gpt-test") -> httpx.Response:
    return httpx.Response(
        200,
        json={
            "model": model,
            "choices": [
                {"message": {"role": "assistant", "content": content}, "finish_reason": "stop"}
            ],
            "usage": {"prompt_tokens": 7, "completion_tokens": 3},
        },
    )


def client() -> LlmClient:
    return LlmClient("http://litellm.test/", SecretStr("sekret-key"), timeout=5.0)


def alias(value: ModelAlias = ModelAlias.SMART) -> CheckedAlias:
    return CheckedAlias.without_chat_data(value, WITH_LOCAL)


@respx.mock
async def test_the_request_names_the_alias_carries_the_key_and_the_tags() -> None:
    route = respx.post(URL).mock(return_value=reply("hello"))
    response = await client().chat(
        alias(ModelAlias.SMART_LOCAL),
        ChatRequest(
            messages=[ChatMessage.system("s"), ChatMessage.user("u")],
            temperature=0.2,
            max_tokens=50,
            tags=["service:enricher", "task:x"],
        ),
    )
    sent = route.calls.last.request
    body = json.loads(sent.content)
    assert body["model"] == "smart-local"
    assert body["messages"] == [
        {"role": "system", "content": "s"},
        {"role": "user", "content": "u"},
    ]
    assert body["temperature"] == 0.2
    assert body["max_tokens"] == 50
    assert body["metadata"] == {"tags": ["service:enricher", "task:x"]}
    assert "response_format" not in body
    assert "tools" not in body
    assert sent.headers["authorization"] == "Bearer sekret-key"
    assert (response.text, response.model, response.prompt_tokens, response.completion_tokens) == (
        "hello",
        "gpt-test",
        7,
        3,
    )


@respx.mock
async def test_a_plain_string_is_not_an_alias() -> None:
    route = respx.post(URL).mock(return_value=reply("x"))
    with pytest.raises(TypeError):
        await client().chat("smart", ChatRequest(messages=[ChatMessage.user("u")]))  # pyright: ignore[reportArgumentType]
    assert not route.called


@respx.mock
async def test_json_mode_strips_a_markdown_fence() -> None:
    route = respx.post(URL).mock(return_value=reply('```json\n{"label": "банки"}\n```'))
    data, _ = await client().chat_json(alias(), ChatRequest(messages=[ChatMessage.user("u")]))
    assert data == {"label": "банки"}
    assert json.loads(route.calls.last.request.content)["response_format"] == {
        "type": "json_object"
    }


@respx.mock
async def test_invalid_or_non_object_json_is_an_error() -> None:
    respx.post(URL).mock(return_value=reply("not json"))
    with pytest.raises(LlmError):
        await client().chat_json(alias(), ChatRequest(messages=[ChatMessage.user("u")]))
    respx.post(URL).mock(return_value=reply("[1, 2]"))
    with pytest.raises(LlmError):
        await client().chat_json(alias(), ChatRequest(messages=[ChatMessage.user("u")]))


@respx.mock
async def test_a_failed_call_says_nothing_about_the_prompt() -> None:
    respx.post(URL).mock(return_value=httpx.Response(500, text=SECRET_PROMPT))
    with pytest.raises(LlmError) as raised:
        await client().chat(alias(), ChatRequest(messages=[ChatMessage.user(SECRET_PROMPT)]))
    assert SECRET_PROMPT not in str(raised.value)
    assert "500" in str(raised.value)


@respx.mock
@pytest.mark.parametrize(
    ("error", "fragment"),
    [
        (httpx.ReadTimeout("t"), "in time"),
        (httpx.ConnectError("c"), "not reachable"),
        (httpx.ReadError("r"), "transport"),
    ],
)
async def test_transport_failures_become_llm_errors(error: Exception, fragment: str) -> None:
    respx.post(URL).mock(side_effect=error)
    with pytest.raises(LlmError, match=fragment):
        await client().chat(alias(), ChatRequest(messages=[ChatMessage.user("u")]))


@respx.mock
async def test_an_answer_without_choices_or_unreadable_is_an_error() -> None:
    respx.post(URL).mock(return_value=httpx.Response(200, json={"model": "m", "choices": []}))
    with pytest.raises(LlmError):
        await client().chat(alias(), ChatRequest(messages=[ChatMessage.user("u")]))
    respx.post(URL).mock(return_value=httpx.Response(200, text="<html>"))
    with pytest.raises(LlmError):
        await client().chat(alias(), ChatRequest(messages=[ChatMessage.user("u")]))


@respx.mock
async def test_neither_the_prompt_nor_the_answer_is_logged() -> None:
    respx.post(URL).mock(return_value=reply("секретный ответ"))
    with structlog.testing.capture_logs() as logs:
        await client().chat(alias(), ChatRequest(messages=[ChatMessage.user(SECRET_PROMPT)]))
    dump = json.dumps(logs, ensure_ascii=False, default=str)
    assert SECRET_PROMPT not in dump
    assert "секретный ответ" not in dump
    assert "sekret-key" not in dump
    assert any(entry.get("alias") == "smart" for entry in logs)


@respx.mock
async def test_tools_are_sent_with_automatic_choice() -> None:
    route = respx.post(URL).mock(return_value=reply("x"))
    tool = {"type": "function", "function": {"name": "f"}}
    await client().chat(alias(), ChatRequest(messages=[ChatMessage.user("u")], tools=[tool]))
    body = json.loads(route.calls.last.request.content)
    assert body["tools"] == [tool]
    assert body["tool_choice"] == "auto"


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("{}", "{}"),
        ('```json\n{"a":1}\n```', '{"a":1}'),
        ('```\n{"a":1}\n```', '{"a":1}'),
        ("  {}  ", "{}"),
    ],
)
def test_fences_are_stripped(text: str, expected: str) -> None:
    assert strip_fence(text) == expected


def counting(paid: list[str], limit: int) -> tuple[LlmClient, MemoryLedger]:
    ledger = MemoryLedger()
    spending = Spending(
        SpendingConfig(paid_aliases=paid, daily_tokens=limit), ZoneInfo("UTC"), ledger
    )
    return LlmClient("http://litellm.test/", SecretStr("k"), timeout=5.0, spending=spending), ledger


def request() -> ChatRequest:
    return ChatRequest(messages=[ChatMessage.user("u")])


@respx.mock
async def test_a_reply_is_counted_per_alias_and_per_the_model_that_answered() -> None:
    respx.post(URL).mock(return_value=reply("hi", model="gemini-test"))
    llm, ledger = counting([], 0)
    await llm.chat(alias(), request())
    assert len(ledger.usage) == 1
    record = ledger.usage[0]
    assert (record.alias, record.model) == ("smart", "gemini-test")
    assert (record.tokens_in, record.tokens_out, record.estimated) == (7, 3, False)


@respx.mock
async def test_a_reply_without_usage_is_counted_by_an_estimate_and_marked() -> None:
    wire = {
        "model": "m",
        "choices": [
            {"message": {"role": "assistant", "content": "abcdef"}, "finish_reason": "stop"}
        ],
    }
    respx.post(URL).mock(return_value=httpx.Response(200, json=wire))
    llm, ledger = counting([], 0)
    response = await llm.chat(alias(), ChatRequest(messages=[ChatMessage.user("123456789")]))
    assert response.estimated
    assert (response.prompt_tokens, response.completion_tokens) == (3, 2)
    assert ledger.usage[0].estimated
    assert (ledger.usage[0].tokens_in, ledger.usage[0].tokens_out) == (3, 2)


@respx.mock
async def test_a_paid_alias_at_its_limit_is_refused_before_anything_is_sent() -> None:
    route = respx.post(URL).mock(return_value=reply("hi"))
    llm, ledger = counting(["smart"], 10)
    await llm.chat(alias(), request())
    assert route.call_count == 1
    with pytest.raises(SpendingRefusedError) as refused:
        await llm.chat(alias(), request())
    assert refused.value.refusal.reason == "limit_reached"
    assert isinstance(refused.value, LlmError)
    assert route.call_count == 1
    assert ledger.outcomes()[-1] is ChainOutcome.REFUSED


@respx.mock
async def test_a_refused_call_steps_down_to_the_local_twin_where_one_runs() -> None:
    route = respx.post(URL).mock(return_value=reply("hi"))
    llm, _ = counting(["smart"], 10)
    await llm.chat(alias(), request())
    response, used = await llm.chat_degrading(alias(), request(), True)
    assert response.text == "hi"
    assert used.alias is ModelAlias.SMART_LOCAL
    assert json.loads(route.calls.last.request.content)["model"] == "smart-local"


@respx.mock
async def test_without_a_local_model_a_refused_smart_call_goes_to_the_small_chain() -> None:
    route = respx.post(URL).mock(return_value=reply("hi"))
    llm, _ = counting(["smart"], 10)
    await llm.chat(alias(), request())
    _, used = await llm.chat_degrading(alias(), request(), False)
    assert used.alias is ModelAlias.SMALL
    assert json.loads(route.calls.last.request.content)["model"] == "small"


@respx.mock
async def test_with_nothing_below_the_refusal_reaches_the_caller_and_nothing_is_sent() -> None:
    route = respx.post(URL).mock(return_value=reply("hi"))
    llm, _ = counting(["small"], 10)
    small = alias(ModelAlias.SMALL)
    await llm.chat(small, request())
    with pytest.raises(SpendingRefusedError):
        await llm.chat_degrading(small, request(), False)
    assert route.call_count == 1


@respx.mock
async def test_a_local_alias_is_never_refused_and_a_private_chat_never_leaves_it() -> None:
    route = respx.post(URL).mock(return_value=reply("hi"))
    llm, _ = counting(["smart"], 1)
    private = alias(ModelAlias.SMART_LOCAL)
    for _ in range(3):
        _, used = await llm.chat_degrading(private, request(), True)
        assert used.alias is ModelAlias.SMART_LOCAL
        assert json.loads(route.calls.last.request.content)["model"] == "smart-local"
    assert route.call_count == 3


@respx.mock
async def test_the_json_variant_steps_down_the_same_way() -> None:
    respx.post(URL).mock(return_value=reply('{"a": 1}'))
    llm, _ = counting(["smart"], 10)
    await llm.chat(alias(), request())
    data, response = await llm.chat_json_degrading(alias(), request(), True)
    assert data == {"a": 1}
    assert response.text == '{"a": 1}'


@respx.mock
async def test_a_429_from_the_gateway_is_noted_as_the_chain_running_out() -> None:
    respx.post(URL).mock(return_value=httpx.Response(429))
    llm, ledger = counting([], 0)
    with pytest.raises(LlmError):
        await llm.chat(alias(), request())
    assert ledger.outcomes() == [ChainOutcome.EXHAUSTED]
    assert ledger.usage == []


@respx.mock
async def test_the_fallback_header_makes_a_reply_degraded() -> None:
    wire = {
        "model": "m",
        "choices": [{"message": {"role": "assistant", "content": "x"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1},
    }
    respx.post(URL).mock(
        return_value=httpx.Response(200, json=wire, headers={"x-litellm-attempted-fallbacks": "2"})
    )
    llm, ledger = counting([], 0)
    response = await llm.chat(alias(), request())
    assert response.fallbacks == 2
    assert ledger.outcomes() == [ChainOutcome.DEGRADED]
