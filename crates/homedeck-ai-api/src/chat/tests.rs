use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use homedeck_ai::chat::{Block, ChatMessage, ChatProvider, ChatRequest, Delta, Role, StopReason};
use homedeck_ai::error::AiError;
use homedeck_ai::profile::{ProviderKind, ProviderProfile, presets};
use homedeck_ai::tools::ToolSpec;
use homedeck_core::CancellationToken;
use serde_json::{Value, json};

use super::{AnthropicChat, OpenAiCompat, provider_for};

const KEY: &str = "sk-test-key-0123456789";

enum Script {
    Reply {
        status: u16,
        headers: Vec<(&'static str, String)>,
        body: String,
    },
    Slow {
        first: String,
        pauses: Vec<(Duration, String)>,
    },
}

fn sse(status: u16, body: &str) -> Script {
    Script::Reply {
        status,
        headers: vec![("content-type", "text/event-stream".to_string())],
        body: body.to_string(),
    }
}

struct Server {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
    handle: Option<JoinHandle<()>>,
}

impl Server {
    fn start(scripts: Vec<Script>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        let handle = std::thread::spawn(move || {
            for script in scripts {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let request = read_request(&mut stream);
                seen.lock().unwrap().push(request);
                respond(&mut stream, script);
            }
        });
        Self {
            port,
            requests,
            handle: Some(handle),
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn requests(&self) -> Vec<String> {
        if let Some(handle) = self.handle.as_ref() {
            for _ in 0..200 {
                if handle.is_finished() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        self.requests.lock().unwrap().clone()
    }
}

fn read_request(stream: &mut TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    while let Ok(count) = stream.read(&mut buffer) {
        if count == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..count]);
        let text = String::from_utf8_lossy(&data);
        if let Some(split) = text.find("\r\n\r\n") {
            let length = text[..split]
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if data.len() >= split + 4 + length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&data).into_owned()
}

fn respond(stream: &mut TcpStream, script: Script) {
    let head = |status: u16, headers: &[(&str, String)]| {
        let mut head = format!("HTTP/1.1 {status} X\r\nconnection: close\r\n");
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        head
    };
    match script {
        Script::Reply {
            status,
            headers,
            body,
        } => {
            let _ = stream.write_all(head(status, &headers).as_bytes());
            let _ = stream.write_all(body.as_bytes());
        }
        Script::Slow { first, pauses } => {
            let _ = stream.write_all(
                head(200, &[("content-type", "text/event-stream".to_string())]).as_bytes(),
            );
            let _ = stream.write_all(first.as_bytes());
            let _ = stream.flush();
            for (pause, chunk) in pauses {
                std::thread::sleep(pause);
                if stream.write_all(chunk.as_bytes()).is_err() {
                    return;
                }
                let _ = stream.flush();
            }
        }
    }
    let _ = stream.flush();
}

fn profile(kind: ProviderKind, base: &str) -> ProviderProfile {
    let id = if kind == ProviderKind::Anthropic {
        "claude"
    } else {
        "ollama"
    };
    let mut profile = presets().into_iter().find(|p| p.id == id).unwrap();
    profile.base_url = base.to_string();
    profile.model = "test-model".to_string();
    profile
}

fn search_tool() -> ToolSpec {
    ToolSpec {
        name: "search_messages".to_string(),
        description: "Search.".to_string(),
        input_schema: json!({ "type": "object", "properties": { "query": { "type": "string" } } }),
    }
}

fn request() -> ChatRequest {
    ChatRequest {
        model: "test-model".to_string(),
        system: "system text".to_string(),
        messages: vec![
            ChatMessage::user_text("what about banks?"),
            ChatMessage {
                role: Role::Assistant,
                blocks: vec![Block::ToolCall {
                    id: "call_1".to_string(),
                    name: "search_messages".to_string(),
                    arguments: json!({ "query": "bank" }),
                }],
            },
            ChatMessage {
                role: Role::User,
                blocks: vec![Block::ToolResult {
                    call_id: "call_1".to_string(),
                    content: "total: 1".to_string(),
                    is_error: false,
                }],
            },
        ],
        tools: vec![search_tool()],
        max_output_tokens: 512,
        temperature: None,
    }
}

fn body_of(raw: &str) -> Value {
    serde_json::from_str(raw.split("\r\n\r\n").nth(1).unwrap()).unwrap()
}

fn run(
    provider: &dyn ChatProvider,
    request: &ChatRequest,
) -> (Result<homedeck_ai::ChatResponse, AiError>, String) {
    let mut text = String::new();
    let result = provider.chat(
        Some(KEY),
        request,
        &CancellationToken::new(),
        &mut |delta| {
            if let Delta::Text(piece) = delta {
                text.push_str(piece);
            }
        },
    );
    (result, text)
}

const OPENAI_TOOL_STREAM: &str = concat!(
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"search_messages\",\"arguments\":\"\"}}]}}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"query\\\":\\\"ba\"}}]}}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"nk\\\"}\"}}]}}]}\n\n",
    "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":18,\"completion_tokens\":4}}\n\n",
    "data: [DONE]\n\n"
);

#[test]
fn openai_request_with_tools_matches_the_documented_shape() {
    let server = Server::start(vec![sse(200, "data: [DONE]\n\n")]);
    let provider = OpenAiCompat::new(&profile(
        ProviderKind::OpenAiCompatible,
        &format!("{}/v1", server.url()),
    ))
    .unwrap();
    let _ = run(&provider, &request());
    let raw = server.requests().remove(0);
    assert!(raw.starts_with("POST /v1/chat/completions "));
    assert!(
        raw.to_lowercase()
            .contains(&format!("authorization: bearer {KEY}"))
    );
    let body = body_of(&raw);
    assert_eq!(body["stream"], true);
    assert_eq!(body["stream_options"]["include_usage"], true);
    assert_eq!(body["max_tokens"], 512);
    assert_eq!(body["tool_choice"], "auto");
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["function"]["name"], "search_messages");
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[2]["role"], "assistant");
    assert!(messages[2]["content"].is_null());
    assert_eq!(
        messages[2]["tool_calls"][0]["function"]["arguments"],
        "{\"query\":\"bank\"}"
    );
    assert_eq!(messages[3]["role"], "tool");
    assert_eq!(messages[3]["tool_call_id"], "call_1");
}

#[test]
fn a_profile_with_the_newer_field_name_sends_max_completion_tokens() {
    let mut profile = profile(ProviderKind::OpenAiCompatible, "http://localhost:1/v1");
    profile.max_tokens_field = homedeck_ai::MaxTokensField::MaxCompletionTokens;
    let body = super::openai_compat::request_body(&profile, &request(), false);
    assert_eq!(body["max_completion_tokens"], 512);
    assert!(body.get("max_tokens").is_none() && body.get("stream_options").is_none());
}

#[test]
fn openai_stream_accumulates_tool_call_arguments_by_index() {
    let server = Server::start(vec![sse(200, OPENAI_TOOL_STREAM)]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    let (response, _) = run(&provider, &request());
    let response = response.unwrap();
    assert_eq!(response.stop, StopReason::ToolUse);
    assert_eq!(response.usage.input_tokens, Some(18));
    assert_eq!(response.usage.output_tokens, Some(4));
    let (id, name, arguments) = response.tool_calls().next().unwrap();
    assert_eq!((id, name), ("call_1", "search_messages"));
    assert_eq!(arguments, &json!({ "query": "bank" }));
}

#[test]
fn openai_tool_arguments_given_as_an_object_are_accepted() {
    let stream = "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c\",\"function\":{\"name\":\"search_messages\",\"arguments\":{\"query\":\"x\"}}}]},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    let server = Server::start(vec![sse(200, stream)]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    let response = run(&provider, &request()).0.unwrap();
    assert_eq!(response.stop, StopReason::ToolUse);
    assert_eq!(
        response.tool_calls().next().unwrap().2,
        &json!({ "query": "x" })
    );
}

#[test]
fn broken_tool_arguments_stay_visible_as_text_for_the_agent_to_reject() {
    let stream = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c\",\"function\":{\"name\":\"search_messages\",\"arguments\":\"{oops\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n";
    let server = Server::start(vec![sse(200, stream)]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    let response = run(&provider, &request()).0.unwrap();
    assert!(response.tool_calls().next().unwrap().2.is_string());
}

#[test]
fn openai_finish_reasons_map_to_stop_reasons() {
    for (reason, expected) in [
        ("stop", StopReason::EndTurn),
        ("length", StopReason::MaxTokens),
        ("content_filter", StopReason::Refusal),
        ("weird", StopReason::Other("weird".to_string())),
    ] {
        let stream = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"hi\"}},\"finish_reason\":\"{reason}\"}}]}}\n\ndata: [DONE]\n\n"
        );
        let server = Server::start(vec![sse(200, &stream)]);
        let provider =
            OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
        let (response, text) = run(&provider, &request());
        assert_eq!(response.unwrap().stop, expected, "{reason}");
        assert_eq!(text, "hi");
    }
}

#[test]
fn an_unsupported_stream_options_field_is_retried_without_it() {
    let server = Server::start(vec![
        Script::Reply {
            status: 400,
            headers: Vec::new(),
            body: "{\"error\":\"Unknown field stream_options\"}".to_string(),
        },
        sse(
            200,
            "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
        ),
        sse(
            200,
            "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
        ),
    ]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    assert_eq!(run(&provider, &request()).1, "ok");
    let _ = run(&provider, &request());
    let requests = server.requests();
    assert!(body_of(&requests[0]).get("stream_options").is_some());
    assert!(body_of(&requests[1]).get("stream_options").is_none());
    assert!(body_of(&requests[2]).get("stream_options").is_none());
}

#[test]
fn a_model_without_tools_is_reported_as_such() {
    let server = Server::start(vec![Script::Reply {
        status: 400,
        headers: Vec::new(),
        body: "{\"error\":\"this model does not support tools\"}".to_string(),
    }]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    assert!(matches!(
        run(&provider, &request()).0,
        Err(AiError::ToolsUnsupported { .. })
    ));
}

#[test]
fn anthropic_request_with_tool_results_matches_the_documented_shape() {
    let server = Server::start(vec![sse(
        200,
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    )]);
    let provider = AnthropicChat::new(&profile(ProviderKind::Anthropic, &server.url())).unwrap();
    let _ = run(&provider, &request());
    let raw = server.requests().remove(0);
    assert!(raw.starts_with("POST /v1/messages "));
    let lower = raw.to_lowercase();
    assert!(lower.contains(&format!("x-api-key: {}", KEY.to_lowercase())));
    assert!(lower.contains("anthropic-version: 2023-06-01"));
    let body = body_of(&raw);
    assert_eq!(body["system"], "system text");
    assert_eq!(body["stream"], true);
    assert_eq!(body["tools"][0]["name"], "search_messages");
    assert!(body["tools"][0]["input_schema"].is_object());
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages[0]["content"][0]["type"], "text");
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(messages[1]["content"][0]["type"], "tool_use");
    assert_eq!(messages[1]["content"][0]["input"]["query"], "bank");
    assert_eq!(messages[2]["role"], "user");
    assert_eq!(messages[2]["content"][0]["type"], "tool_result");
    assert_eq!(messages[2]["content"][0]["tool_use_id"], "call_1");
}

const ANTHROPIC_STREAM: &str = concat!(
    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-sonnet-5-5\",\"usage\":{\"input_tokens\":30,\"output_tokens\":1}}}\n\n",
    "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"secret thoughts\"}}\n\n",
    "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Looking.\"}}\n\n",
    "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"search_messages\",\"input\":{}}}\n\n",
    "event: ping\ndata: {\"type\":\"ping\"}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"query\\\": \\\"ba\"}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"nk\\\"}\"}}\n\n",
    "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":45}}\n\n",
    "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
);

#[test]
fn anthropic_stream_joins_input_json_deltas() {
    let server = Server::start(vec![sse(200, ANTHROPIC_STREAM)]);
    let provider = AnthropicChat::new(&profile(ProviderKind::Anthropic, &server.url())).unwrap();
    let (response, text) = run(&provider, &request());
    let response = response.unwrap();
    assert_eq!(response.stop, StopReason::ToolUse);
    assert_eq!(response.usage.output_tokens, Some(45));
    assert_eq!(response.model, "claude-sonnet-5-5");
    let (id, name, arguments) = response.tool_calls().next().unwrap();
    assert_eq!((id, name), ("toolu_1", "search_messages"));
    assert_eq!(arguments, &json!({ "query": "bank" }));
    assert_eq!(text, "Looking.");
}

#[test]
fn anthropic_thinking_blocks_are_not_part_of_the_answer() {
    let server = Server::start(vec![sse(200, ANTHROPIC_STREAM)]);
    let provider = AnthropicChat::new(&profile(ProviderKind::Anthropic, &server.url())).unwrap();
    let (response, text) = run(&provider, &request());
    assert!(!response.unwrap().text().contains("secret"));
    assert!(!text.contains("secret"));
}

#[test]
fn anthropic_error_event_becomes_an_error() {
    let stream = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"quoted user text\"}}\n\n";
    let server = Server::start(vec![sse(200, stream)]);
    let provider = AnthropicChat::new(&profile(ProviderKind::Anthropic, &server.url())).unwrap();
    let error = run(&provider, &request()).0.unwrap_err();
    assert!(matches!(error, AiError::Transport { .. }));
    assert!(!error.to_string().contains("quoted"));
}

#[test]
fn http_is_refused_for_a_non_loopback_host() {
    let mut remote = profile(ProviderKind::OpenAiCompatible, "http://api.example.org/v1");
    assert!(matches!(
        provider_for(&remote),
        Err(AiError::BadEndpoint { .. })
    ));
    remote.base_url = "http://localhost.evil.example/v1".to_string();
    assert!(provider_for(&remote).is_err());
    remote.kind = ProviderKind::Anthropic;
    remote.base_url = "http://api.anthropic.com".to_string();
    assert!(provider_for(&remote).is_err());
}

#[test]
fn a_redirect_to_another_host_is_refused() {
    let server = Server::start(vec![Script::Reply {
        status: 302,
        headers: vec![("location", "http://127.0.0.1:1/elsewhere".to_string())],
        body: String::new(),
    }]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    let error = run(&provider, &request()).0.unwrap_err();
    assert!(matches!(error, AiError::Status { status: 302, .. }));
    assert_eq!(server.requests().len(), 1);
}

fn rate_limited() -> Script {
    Script::Reply {
        status: 429,
        headers: vec![("retry-after", "0".to_string())],
        body: "{}".to_string(),
    }
}

#[test]
fn rate_limit_honours_retry_after_once() {
    let ok = "data: {\"choices\":[{\"delta\":{\"content\":\"fine\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    let server = Server::start(vec![rate_limited(), sse(200, ok)]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    assert_eq!(run(&provider, &request()).1, "fine");

    let server = Server::start(vec![rate_limited(), rate_limited(), sse(200, ok)]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    assert!(matches!(
        run(&provider, &request()).0,
        Err(AiError::RateLimited { .. })
    ));
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn a_long_retry_after_is_not_waited_for() {
    let server = Server::start(vec![Script::Reply {
        status: 429,
        headers: vec![("retry-after", "3600".to_string())],
        body: String::new(),
    }]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    match run(&provider, &request()).0 {
        Err(AiError::RateLimited {
            retry_after_secs, ..
        }) => assert_eq!(retry_after_secs, 3600),
        other => panic!("{other:?}"),
    }
}

#[test]
fn server_errors_are_retried_only_before_the_first_byte() {
    let ok = "data: {\"choices\":[{\"delta\":{\"content\":\"fine\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    let unavailable = || Script::Reply {
        status: 503,
        headers: Vec::new(),
        body: String::new(),
    };
    let server = Server::start(vec![unavailable(), unavailable(), sse(200, ok)]);
    let provider = OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url()))
        .unwrap()
        .fast();
    assert_eq!(run(&provider, &request()).1, "fine");

    let server = Server::start(vec![
        unavailable(),
        unavailable(),
        unavailable(),
        sse(200, ok),
    ]);
    let provider = OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url()))
        .unwrap()
        .fast();
    assert!(matches!(
        run(&provider, &request()).0,
        Err(AiError::Status { status: 503, .. })
    ));
    assert_eq!(server.requests().len(), 3);

    let cut = "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n";
    let server = Server::start(vec![sse(200, cut), sse(200, ok)]);
    let provider = OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url()))
        .unwrap()
        .fast();
    let (result, text) = run(&provider, &request());
    assert!(matches!(result, Err(AiError::Transport { .. })));
    assert_eq!(text, "partial");
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn the_key_never_appears_in_an_error_message() {
    let echo = format!("{{\"error\":\"bad key {KEY} and user text\"}}");
    for status in [401u16, 400, 404, 500] {
        let server = Server::start(vec![Script::Reply {
            status,
            headers: Vec::new(),
            body: echo.clone(),
        }]);
        let provider = OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url()))
            .unwrap()
            .fast();
        let error = run(&provider, &request()).0.unwrap_err();
        let shown = format!("{error} {error:?}");
        assert!(
            !shown.contains(KEY) && !shown.contains("user text"),
            "{shown}"
        );
    }
    let provider = OpenAiCompat::new(&profile(
        ProviderKind::OpenAiCompatible,
        "http://127.0.0.1:1",
    ))
    .unwrap()
    .fast();
    let error = run(&provider, &request()).0.unwrap_err();
    assert!(!format!("{error:?}").contains(KEY));
}

#[test]
fn cancelling_mid_stream_closes_the_connection_and_keeps_partial_text() {
    let chunk = |text: &str| {
        format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\n")
    };
    let server = Server::start(vec![Script::Slow {
        first: chunk("one "),
        pauses: (0..40)
            .map(|_| (Duration::from_millis(50), chunk("more ")))
            .collect(),
    }]);
    let provider =
        OpenAiCompat::new(&profile(ProviderKind::OpenAiCompatible, &server.url())).unwrap();
    let cancel = CancellationToken::new();
    let mut text = String::new();
    let started = std::time::Instant::now();
    let result = provider.chat(Some(KEY), &request(), &cancel, &mut |delta| {
        if let Delta::Text(piece) = delta {
            text.push_str(piece);
            cancel.cancel();
        }
    });
    assert!(matches!(result, Err(AiError::Cancelled)));
    assert!(text.starts_with("one "));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn models_are_listed_from_the_provider() {
    let server = Server::start(vec![Script::Reply {
        status: 200,
        headers: vec![("content-type", "application/json".to_string())],
        body: "{\"data\":[{\"id\":\"b-model\"},{\"id\":\"a-model\"}]}".to_string(),
    }]);
    let profile = profile(
        ProviderKind::OpenAiCompatible,
        &format!("{}/v1", server.url()),
    );
    let ids = super::list_models(&profile, Some(KEY), &CancellationToken::new()).unwrap();
    assert_eq!(ids, ["a-model", "b-model"]);
    assert!(server.requests()[0].starts_with("GET /v1/models "));
}
