//! Chat Completions with tools and a stream: NVIDIA, OpenRouter, OpenCode Zen, Groq, OpenAI,
//! Ollama and LM Studio all speak it, each a little differently.

use std::collections::BTreeMap;
use std::io::BufReader;
use std::sync::atomic::{AtomicBool, Ordering};

use homedeck_ai::chat::{
    Block, ChatMessage, ChatProvider, ChatRequest, ChatResponse, Delta, Role, StopReason, Usage,
};
use homedeck_ai::error::AiError;
use homedeck_ai::profile::{MaxTokensField, ProviderProfile};
use homedeck_core::CancellationToken;
use serde_json::{Value, json};

use super::finish::{MALFORMED, PROVIDER_ERROR, drive};
use super::transport::{Transport, checked_base};

pub struct OpenAiCompat {
    profile: ProviderProfile,
    base: String,
    transport: Transport,
    stream_options: AtomicBool,
}

impl OpenAiCompat {
    pub fn new(profile: &ProviderProfile) -> Result<Self, AiError> {
        Ok(Self {
            base: checked_base(profile)?,
            transport: Transport::new(&profile.id, &profile.model),
            profile: profile.clone(),
            stream_options: AtomicBool::new(true),
        })
    }

    #[cfg(test)]
    pub(crate) fn fast(mut self) -> Self {
        self.transport.pauses = vec![std::time::Duration::from_millis(1); 2];
        self
    }

    pub(crate) fn body(&self, request: &ChatRequest) -> Value {
        request_body(
            &self.profile,
            request,
            self.stream_options.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn headers(&self, key: Option<&str>) -> Vec<(String, String)> {
        let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            headers.push(("authorization".to_string(), format!("Bearer {key}")));
        }
        headers.extend(self.profile.extra_headers.iter().cloned());
        headers
    }

    pub(crate) fn models_url(&self) -> String {
        format!("{}/models", self.base)
    }
}

impl ChatProvider for OpenAiCompat {
    fn id(&self) -> &str {
        &self.profile.id
    }

    fn chat(
        &self,
        key: Option<&str>,
        request: &ChatRequest,
        cancel: &CancellationToken,
        on_delta: &mut dyn FnMut(Delta<'_>),
    ) -> Result<ChatResponse, AiError> {
        let url = format!("{}/chat/completions", self.base);
        let headers = self.headers(key);
        let reply = loop {
            let body = self.body(request);
            match self.transport.post_json(&url, &headers, &body, cancel) {
                Ok(reply) => break reply,
                Err(rejected) => {
                    let tools_refused = rejected.status == 400
                        && !request.tools.is_empty()
                        && rejected.hint.contains("tool")
                        && (rejected.hint.contains("not support")
                            || rejected.hint.contains("unsupported"));
                    if tools_refused {
                        return Err(AiError::ToolsUnsupported {
                            provider: self.profile.id.clone(),
                        });
                    }
                    if rejected.status == 400
                        && rejected.hint.contains("stream_options")
                        && self.stream_options.swap(false, Ordering::Relaxed)
                    {
                        continue;
                    }
                    return Err(rejected.error);
                }
            }
        };
        let reader = BufReader::new(reply.into_body().into_reader());
        let mut state = State::default();
        drive(&self.profile.id, reader, cancel, |event| {
            state.event(&event.data, on_delta)
        })?;
        state.finish(&self.profile.id, &request.model)
    }
}

pub(crate) fn request_body(
    profile: &ProviderProfile,
    request: &ChatRequest,
    stream_options: bool,
) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": request.system })];
    for message in &request.messages {
        push_message(&mut messages, message);
    }
    let field = match profile.max_tokens_field {
        MaxTokensField::MaxTokens => "max_tokens",
        MaxTokensField::MaxCompletionTokens => "max_completion_tokens",
    };
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        field: request.max_output_tokens,
        "stream": true,
    });
    if stream_options {
        body["stream_options"] = json!({ "include_usage": true });
    }
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|tool| {
                json!({ "type": "function", "function": {
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.input_schema,
                } })
            })
            .collect();
        body["tool_choice"] = json!("auto");
    }
    body
}

fn push_message(messages: &mut Vec<Value>, message: &ChatMessage) {
    match message.role {
        Role::User => {
            for block in &message.blocks {
                if let Block::ToolResult {
                    call_id, content, ..
                } = block
                {
                    messages.push(json!({
                        "role": "tool", "tool_call_id": call_id, "content": content,
                    }));
                }
            }
            let text = message.text();
            if !text.is_empty() {
                messages.push(json!({ "role": "user", "content": text }));
            }
        }
        Role::Assistant => {
            let text = message.text();
            let calls: Vec<Value> = message
                .blocks
                .iter()
                .filter_map(|block| match block {
                    Block::ToolCall {
                        id,
                        name,
                        arguments,
                    } => Some(json!({
                        "id": id, "type": "function",
                        "function": { "name": name, "arguments": arguments.to_string() },
                    })),
                    _ => None,
                })
                .collect();
            let mut entry = json!({
                "role": "assistant",
                "content": if text.is_empty() { Value::Null } else { json!(text) },
            });
            if !calls.is_empty() {
                entry["tool_calls"] = Value::Array(calls);
            }
            messages.push(entry);
        }
    }
}

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    arguments: String,
    announced: bool,
}

#[derive(Default)]
struct State {
    text: String,
    calls: BTreeMap<u64, Call>,
    finish: Option<String>,
    usage: Usage,
    model: String,
    done: bool,
}

impl State {
    fn event(&mut self, data: &str, on_delta: &mut dyn FnMut(Delta<'_>)) -> Result<bool, String> {
        if data.trim() == "[DONE]" {
            self.done = true;
            return Ok(false);
        }
        let value: Value = serde_json::from_str(data).map_err(|_| MALFORMED.to_string())?;
        if value.get("error").is_some() {
            return Err(PROVIDER_ERROR.to_string());
        }
        if let Some(model) = value["model"].as_str() {
            self.model = model.to_string();
        }
        if let Some(usage) = value.get("usage").filter(|usage| usage.is_object()) {
            self.usage = Usage {
                input_tokens: usage["prompt_tokens"].as_u64(),
                output_tokens: usage["completion_tokens"].as_u64(),
            };
        }
        let Some(choice) = value["choices"].get(0) else {
            return Ok(true);
        };
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish = Some(reason.to_string());
        }
        let delta = &choice["delta"];
        if let Some(text) = delta["content"].as_str().filter(|text| !text.is_empty()) {
            self.text.push_str(text);
            on_delta(Delta::Text(text));
        }
        for part in delta["tool_calls"].as_array().into_iter().flatten() {
            let index = part["index"].as_u64().unwrap_or(0);
            let call = self.calls.entry(index).or_default();
            if let Some(id) = part["id"].as_str().filter(|id| !id.is_empty()) {
                call.id = id.to_string();
            }
            let function = &part["function"];
            if let Some(name) = function["name"].as_str().filter(|name| !name.is_empty()) {
                call.name = name.to_string();
            }
            match &function["arguments"] {
                Value::String(piece) => call.arguments.push_str(piece),
                Value::Object(_) => call.arguments = function["arguments"].to_string(),
                _ => {}
            }
            if !call.announced && !call.name.is_empty() {
                call.announced = true;
                on_delta(Delta::ToolCallStarted { name: &call.name });
            }
        }
        Ok(true)
    }

    fn finish(self, provider: &str, asked_model: &str) -> Result<ChatResponse, AiError> {
        let mut blocks = Vec::new();
        if !self.text.is_empty() {
            blocks.push(Block::text(self.text));
        }
        let had_calls = !self.calls.is_empty();
        for (index, call) in self.calls {
            let arguments = if call.arguments.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&call.arguments).unwrap_or(Value::String(call.arguments))
            };
            blocks.push(Block::ToolCall {
                id: if call.id.is_empty() {
                    format!("call_{index}")
                } else {
                    call.id
                },
                name: call.name,
                arguments,
            });
        }
        if !self.done && self.finish.is_none() {
            return Err(AiError::Transport {
                provider: provider.to_string(),
                kind: "the stream ended early".to_string(),
            });
        }
        let stop = match self.finish.as_deref() {
            Some("tool_calls") | Some("function_call") => StopReason::ToolUse,
            Some("length") => StopReason::MaxTokens,
            Some("content_filter") => StopReason::Refusal,
            Some("stop") | None if had_calls => StopReason::ToolUse,
            Some("stop") | None => StopReason::EndTurn,
            Some(other) => StopReason::Other(other.to_string()),
        };
        Ok(ChatResponse {
            blocks,
            stop,
            usage: self.usage,
            model: if self.model.is_empty() {
                asked_model.to_string()
            } else {
                self.model
            },
        })
    }
}
