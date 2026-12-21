use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::privacy::{LocalOnlyLookup, ModelAlias, Scope, check};

struct Nobody;

#[async_trait]
impl LocalOnlyLookup for Nobody {
    async fn any_local_only(&self, _chat_ids: &[i64]) -> Result<bool> {
        Ok(false)
    }
    async fn any_local_only_anywhere(&self) -> Result<bool> {
        Ok(false)
    }
}

async fn alias(requested: ModelAlias) -> CheckedAlias {
    check(requested, &Scope::AllChats, &Nobody).await.unwrap()
}

fn answer(content: &str) -> Value {
    json!({
        "model": "gemini-test",
        "choices": [{ "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 11, "completion_tokens": 3 }
    })
}

async fn client(server: &MockServer) -> LlmClient {
    LlmClient::new(
        &server.uri(),
        SecretString::new("sk-test"),
        Duration::from_secs(5),
    )
    .unwrap()
}

async fn sent(server: &MockServer) -> Value {
    server
        .received_requests()
        .await
        .unwrap()
        .last()
        .unwrap()
        .body_json()
        .unwrap()
}

#[tokio::test]
async fn the_request_names_the_alias_and_carries_the_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer sk-test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer("hi")))
        .mount(&server)
        .await;
    let request = ChatRequest {
        messages: vec![ChatMessage::system("be brief"), ChatMessage::user("hello")],
        temperature: Some(0.2),
        max_tokens: Some(50),
        tags: vec!["service:agent".into(), "task:ask".into()],
        ..ChatRequest::default()
    };
    let response = client(&server)
        .await
        .chat(alias(ModelAlias::Smart).await, request)
        .await
        .unwrap();
    assert_eq!(response.text(), "hi");
    assert_eq!(response.model, "gemini-test");
    assert_eq!(response.prompt_tokens, 11);
    assert_eq!(response.completion_tokens, 3);
    assert_eq!(response.finish_reason.as_deref(), Some("stop"));

    let body = sent(&server).await;
    assert_eq!(body["model"], "smart");
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["content"], "hello");
    assert_eq!(
        body["metadata"]["tags"],
        json!(["service:agent", "task:ask"])
    );
    assert_eq!(body["max_tokens"], 50);
    assert!(body.get("tools").is_none());
    assert!(body.get("response_format").is_none());
}

#[tokio::test]
async fn tools_ask_for_automatic_choice() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer("x")))
        .mount(&server)
        .await;
    let request = ChatRequest {
        messages: vec![ChatMessage::user("q")],
        tools: vec![json!({ "type": "function", "function": { "name": "t" } })],
        ..ChatRequest::default()
    };
    client(&server)
        .await
        .chat(alias(ModelAlias::Smart).await, request)
        .await
        .unwrap();
    let body = sent(&server).await;
    assert_eq!(body["model"], "smart");
    assert_eq!(body["tool_choice"], "auto");
    assert_eq!(body["tools"][0]["function"]["name"], "t");
}

#[tokio::test]
async fn a_tool_call_in_the_answer_is_returned() {
    let server = MockServer::start().await;
    let wire = json!({
        "model": "m",
        "choices": [{ "message": { "role": "assistant", "content": null, "tool_calls": [
            { "id": "call_1", "type": "function", "function": { "name": "search_messages", "arguments": "{\"query\":\"x\"}" } }
        ] }, "finish_reason": "tool_calls" }]
    });
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(wire))
        .mount(&server)
        .await;
    let response = client(&server)
        .await
        .chat(alias(ModelAlias::Smart).await, ChatRequest::default())
        .await
        .unwrap();
    let calls = response.message.tool_calls.unwrap();
    assert_eq!(calls[0].function.name, "search_messages");
    assert_eq!(calls[0].id, "call_1");
    assert_eq!(response.prompt_tokens, 0);
}

#[tokio::test]
async fn json_mode_is_requested_and_a_fence_is_stripped() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer("```json\n{\"n\": 7}\n```")))
        .mount(&server)
        .await;
    #[derive(serde::Deserialize)]
    struct Out {
        n: u32,
    }
    let (out, _): (Out, _) = client(&server)
        .await
        .chat_json(alias(ModelAlias::Smart).await, ChatRequest::default())
        .await
        .unwrap();
    assert_eq!(out.n, 7);
    assert_eq!(
        sent(&server).await["response_format"]["type"],
        "json_object"
    );
}

#[tokio::test]
async fn a_reply_that_is_not_json_is_an_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer("not json")))
        .mount(&server)
        .await;
    let result: Result<(Value, _)> = client(&server)
        .await
        .chat_json(alias(ModelAlias::Smart).await, ChatRequest::default())
        .await;
    assert!(matches!(result, Err(CommonError::Llm(reason)) if reason.contains("did not parse")));
}

#[tokio::test]
async fn a_failing_gateway_is_an_error_that_leaks_no_prompt() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let request = ChatRequest {
        messages: vec![ChatMessage::user("SECRET-PROMPT-TEXT")],
        ..ChatRequest::default()
    };
    let error = client(&server)
        .await
        .chat(alias(ModelAlias::Smart).await, request)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("500"), "{error}");
    assert!(error.contains("smart"), "{error}");
    assert!(!error.contains("SECRET-PROMPT-TEXT"));
}

#[tokio::test]
async fn an_answer_without_choices_is_an_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "choices": [] })))
        .mount(&server)
        .await;
    let error = client(&server)
        .await
        .chat(alias(ModelAlias::Smart).await, ChatRequest::default())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("without choices"));
}

#[tokio::test]
async fn an_unreachable_gateway_says_so() {
    let client = LlmClient::new(
        "http://127.0.0.1:1",
        SecretString::new("k"),
        Duration::from_secs(2),
    )
    .unwrap();
    let error = client
        .chat(alias(ModelAlias::Smart).await, ChatRequest::default())
        .await
        .unwrap_err();
    assert!(matches!(error, CommonError::Llm(_)));
}

#[test]
fn a_fence_with_or_without_a_language_is_removed() {
    assert_eq!(strip_fence("```json\n{\"a\":1}\n```"), "{\"a\":1}");
    assert_eq!(strip_fence("```\n{\"a\":1}\n```"), "{\"a\":1}");
    assert_eq!(strip_fence("  {\"a\":1}  "), "{\"a\":1}");
}

#[test]
fn messages_have_their_roles() {
    assert_eq!(ChatMessage::system("s").role, "system");
    assert_eq!(ChatMessage::assistant("a").role, "assistant");
    let tool = ChatMessage::tool("id1", "result");
    assert_eq!(tool.role, "tool");
    assert_eq!(tool.tool_call_id.as_deref(), Some("id1"));
    let value = serde_json::to_value(ChatMessage::user("u")).unwrap();
    assert!(value.get("tool_calls").is_none());
}

mod spending {
    use std::sync::{Arc, Mutex};

    use jiff::tz::TimeZone;

    use super::*;
    use crate::config::SpendingConfig;
    use crate::spending::{
        ChainOutcome, ChainRecord, Refusal, Spending, SpendingLedger, UsageRecord,
    };

    #[derive(Default)]
    struct Ledger {
        usage: Mutex<Vec<UsageRecord>>,
        chain: Mutex<Vec<ChainRecord>>,
    }

    #[async_trait]
    impl SpendingLedger for Ledger {
        async fn used_tokens(&self, day: &str, alias: &str) -> Result<u64> {
            Ok(self
                .usage
                .lock()
                .unwrap()
                .iter()
                .filter(|record| record.day == day && record.alias == alias)
                .map(|record| record.tokens_in + record.tokens_out)
                .sum())
        }
        async fn add_usage(&self, record: &UsageRecord) -> Result<()> {
            self.usage.lock().unwrap().push(record.clone());
            Ok(())
        }
        async fn note_chain(&self, record: &ChainRecord) -> Result<()> {
            self.chain.lock().unwrap().push(record.clone());
            Ok(())
        }
    }

    fn counting(server: &MockServer, paid: &[&str], limit: u64) -> (LlmClient, Arc<Ledger>) {
        let ledger = Arc::new(Ledger::default());
        let config = SpendingConfig {
            paid_aliases: paid.iter().map(|alias| (*alias).to_string()).collect(),
            daily_tokens: limit,
            ..SpendingConfig::default()
        };
        let spending = Spending::new(config, TimeZone::UTC, ledger.clone());
        let client = LlmClient::new(
            &server.uri(),
            SecretString::new("sk-test"),
            Duration::from_secs(5),
        )
        .unwrap()
        .with_spending(spending);
        (client, ledger)
    }

    async fn local(requested: ModelAlias) -> CheckedAlias {
        crate::privacy::check_for(true, requested, &Scope::AllChats, &Nobody)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_reply_is_counted_per_alias_and_per_the_model_that_answered() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer("hi")))
            .mount(&server)
            .await;
        let (client, ledger) = counting(&server, &[], 0);
        client
            .chat(alias(ModelAlias::Smart).await, ChatRequest::default())
            .await
            .unwrap();
        let usage = ledger.usage.lock().unwrap();
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0].alias, "smart");
        assert_eq!(usage[0].model, "gemini-test");
        assert_eq!((usage[0].tokens_in, usage[0].tokens_out), (11, 3));
        assert!(!usage[0].estimated);
    }

    #[tokio::test]
    async fn a_reply_without_usage_is_counted_by_an_estimate_and_marked() {
        let server = MockServer::start().await;
        let wire = json!({
            "model": "m",
            "choices": [{ "message": { "role": "assistant", "content": "abcdef" }, "finish_reason": "stop" }]
        });
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(wire))
            .mount(&server)
            .await;
        let (client, ledger) = counting(&server, &[], 0);
        let request = ChatRequest {
            messages: vec![ChatMessage::user("123456789")],
            ..ChatRequest::default()
        };
        let response = client
            .chat(alias(ModelAlias::Smart).await, request)
            .await
            .unwrap();
        assert!(response.estimated);
        assert_eq!(response.prompt_tokens, 3);
        assert_eq!(response.completion_tokens, 2);
        let usage = ledger.usage.lock().unwrap();
        assert_eq!((usage[0].tokens_in, usage[0].tokens_out), (3, 2));
        assert!(usage[0].estimated);
    }

    #[tokio::test]
    async fn a_paid_alias_at_its_limit_is_refused_before_anything_is_sent() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer("hi")))
            .mount(&server)
            .await;
        let (client, ledger) = counting(&server, &["smart"], 14);
        let smart = alias(ModelAlias::Smart).await;
        client.chat(smart, ChatRequest::default()).await.unwrap();
        let error = client
            .chat(smart, ChatRequest::default())
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            CommonError::Spending(Refusal::LimitReached {
                used: 14,
                limit: 14,
                ..
            })
        ));
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
        let chain = ledger.chain.lock().unwrap();
        assert_eq!(chain.last().unwrap().outcome, ChainOutcome::Refused);
    }

    #[tokio::test]
    async fn a_refused_call_steps_down_to_the_local_twin_where_one_runs() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer("hi")))
            .mount(&server)
            .await;
        let (client, _) = counting(&server, &["smart"], 14);
        let smart = alias(ModelAlias::Smart).await;
        client.chat(smart, ChatRequest::default()).await.unwrap();
        let (_, used) = client
            .chat_degrading(smart, ChatRequest::default(), true)
            .await
            .unwrap();
        assert_eq!(used.alias(), ModelAlias::SmartLocal);
        assert_eq!(sent(&server).await["model"], "smart-local");
    }

    #[tokio::test]
    async fn without_a_local_model_a_refused_smart_call_goes_to_the_small_chain() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer("hi")))
            .mount(&server)
            .await;
        let (client, _) = counting(&server, &["smart"], 14);
        let smart = alias(ModelAlias::Smart).await;
        client.chat(smart, ChatRequest::default()).await.unwrap();
        let (_, used) = client
            .chat_degrading(smart, ChatRequest::default(), false)
            .await
            .unwrap();
        assert_eq!(used.alias(), ModelAlias::Small);
        let requests = server.received_requests().await.unwrap();
        let last: Value = requests[1].body_json().unwrap();
        assert_eq!(last["model"], "small");
    }

    #[tokio::test]
    async fn when_nothing_is_left_below_the_refusal_reaches_the_caller_and_nothing_is_sent() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer("hi")))
            .mount(&server)
            .await;
        let (client, _) = counting(&server, &["small"], 14);
        let small = alias(ModelAlias::Small).await;
        client.chat(small, ChatRequest::default()).await.unwrap();
        let error = client
            .chat_degrading(small, ChatRequest::default(), false)
            .await
            .unwrap_err();
        assert!(matches!(error, CommonError::Spending(_)));
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_local_alias_is_never_refused_and_is_the_only_one_a_private_chat_gets() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer("hi")))
            .mount(&server)
            .await;
        let (client, _) = counting(&server, &["smart"], 1);
        let private = local(ModelAlias::SmartLocal).await;
        for _ in 0..3 {
            let (_, used) = client
                .chat_degrading(private, ChatRequest::default(), true)
                .await
                .unwrap();
            assert_eq!(used.alias(), ModelAlias::SmartLocal);
        }
        for request in server.received_requests().await.unwrap() {
            let body: Value = request.body_json().unwrap();
            assert_eq!(body["model"], "smart-local");
        }
    }

    #[tokio::test]
    async fn a_429_from_the_gateway_is_noted_as_the_chain_running_out() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(429))
            .mount(&server)
            .await;
        let (client, ledger) = counting(&server, &[], 0);
        client
            .chat(alias(ModelAlias::Smart).await, ChatRequest::default())
            .await
            .unwrap_err();
        let chain = ledger.chain.lock().unwrap();
        assert_eq!(chain[0].outcome, ChainOutcome::Exhausted);
        assert!(ledger.usage.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_fallback_header_makes_a_reply_degraded() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("x-litellm-attempted-fallbacks", "2")
                    .set_body_json(answer("hi")),
            )
            .mount(&server)
            .await;
        let (client, ledger) = counting(&server, &[], 0);
        let response = client
            .chat(alias(ModelAlias::Smart).await, ChatRequest::default())
            .await
            .unwrap();
        assert_eq!(response.fallbacks, 2);
        assert_eq!(
            ledger.chain.lock().unwrap()[0].outcome,
            ChainOutcome::Degraded
        );
    }
}
