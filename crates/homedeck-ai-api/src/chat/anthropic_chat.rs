//! The Messages API with tools and a stream.

use std::collections::BTreeMap;
use std::io::BufReader;

use homedeck_ai::chat::{
    Block, ChatMessage, ChatProvider, ChatRequest, ChatResponse, Delta, Role, StopReason, Usage,
};
use homedeck_ai::error::AiError;
use homedeck_ai::profile::ProviderProfile;
use homedeck_core::CancellationToken;
use serde_json::{Value, json};

use super::finish::{MALFORMED, PROVIDER_ERROR, drive};
use super::transport::{Transport, checked_base};

const API_VERSION: &str = "2023-06-01";

pub struct AnthropicChat {
    profile: ProviderProfile,
    base: String,
    transport: Transport,
}

impl AnthropicChat {
    pub fn new(profile: &ProviderProfile) -> Result<Self, AiError> {
        Ok(Self {
            base: checked_base(profile)?,
            transport: Transport::new(&profile.id, &profile.model),
            profile: profile.clone(),
        })
    }

    pub(crate) fn headers(&self, key: Option<&str>) -> Vec<(String, String)> {
        let mut headers = vec![
            ("anthropic-version".to_string(), API_VERSION.to_string()),
            ("content-type".to_string(), "application/json".to_string()),
        ];
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            headers.push(("x-api-key".to_string(), key.to_string()));
        }
        headers.extend(self.profile.extra_headers.iter().cloned());
        headers
    }

    pub(crate) fn models_url(&self) -> String {
        format!("{}/v1/models", self.base)
    }
}

impl ChatProvider for AnthropicChat {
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
        let url = format!("{}/v1/messages", self.base);
        let reply = self
            .transport
            .post_json(&url, &self.headers(key), &request_body(request), cancel)
            .map_err(|rejected| rejected.error)?;
        let reader = BufReader::new(reply.into_body().into_reader());
        let mut state = State::default();
        drive(&self.profile.id, reader, cancel, |event| {
            state.event(&event.data, on_delta)
        })?;
        state.finish(&self.profile.id, &request.model)
    }
}

pub(crate) fn request_body(request: &ChatRequest) -> Value {
    let mut body = json!({
        "model": request.model,
        "max_tokens": request.max_output_tokens,
        "stream": true,
        "system": request.system,
        "messages": request.messages.iter().map(message).collect::<Vec<_>>(),
    });
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": tool.input_schema,
                })
            })
            .collect();
    }
    body
}

fn message(message: &ChatMessage) -> Value {
    let role = match message.role {
        Role::User => "user",
        Role::Assistant => "assistant",
    };
    let content: Vec<Value> = message
        .blocks
        .iter()
        .map(|block| match block {
            Block::Text { text } => json!({ "type": "text", "text": text }),
            Block::ToolCall {
                id,
                name,
                arguments,
            } => json!({ "type": "tool_use", "id": id, "name": name, "input": arguments }),
            Block::ToolResult {
                call_id,
                content,
                is_error,
            } => json!({
                "type": "tool_result", "tool_use_id": call_id,
                "content": content, "is_error": is_error,
            }),
        })
        .collect();
    json!({ "role": role, "content": content })
}

enum Slot {
    Text(String),
    Tool {
        id: String,
        name: String,
        json: String,
    },
    Ignored,
}

#[derive(Default)]
struct State {
    slots: BTreeMap<u64, Slot>,
    stop: Option<String>,
    usage: Usage,
    model: String,
    stopped: bool,
}

impl State {
    fn event(&mut self, data: &str, on_delta: &mut dyn FnMut(Delta<'_>)) -> Result<bool, String> {
        let value: Value = serde_json::from_str(data).map_err(|_| MALFORMED.to_string())?;
        let index = value["index"].as_u64().unwrap_or(0);
        match value["type"].as_str().unwrap_or("") {
            "error" => return Err(PROVIDER_ERROR.to_string()),
            "message_start" => {
                let message = &value["message"];
                if let Some(model) = message["model"].as_str() {
                    self.model = model.to_string();
                }
                self.usage.input_tokens = message["usage"]["input_tokens"].as_u64();
                self.usage.output_tokens = message["usage"]["output_tokens"].as_u64();
            }
            "content_block_start" => {
                let block = &value["content_block"];
                let slot = match block["type"].as_str() {
                    Some("text") => Slot::Text(block["text"].as_str().unwrap_or("").to_string()),
                    Some("tool_use") => {
                        let name = block["name"].as_str().unwrap_or("").to_string();
                        on_delta(Delta::ToolCallStarted { name: &name });
                        Slot::Tool {
                            id: block["id"].as_str().unwrap_or("").to_string(),
                            name,
                            json: String::new(),
                        }
                    }
                    _ => Slot::Ignored,
                };
                self.slots.insert(index, slot);
            }
            "content_block_delta" => {
                let delta = &value["delta"];
                match (self.slots.get_mut(&index), delta["type"].as_str()) {
                    (Some(Slot::Text(text)), Some("text_delta")) => {
                        let piece = delta["text"].as_str().unwrap_or("");
                        text.push_str(piece);
                        on_delta(Delta::Text(piece));
                    }
                    (Some(Slot::Tool { json, .. }), Some("input_json_delta")) => {
                        json.push_str(delta["partial_json"].as_str().unwrap_or(""));
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(reason) = value["delta"]["stop_reason"].as_str() {
                    self.stop = Some(reason.to_string());
                }
                if let Some(output) = value["usage"]["output_tokens"].as_u64() {
                    self.usage.output_tokens = Some(output);
                }
            }
            "message_stop" => {
                self.stopped = true;
                return Ok(false);
            }
            _ => {}
        }
        Ok(true)
    }

    fn finish(self, provider: &str, asked_model: &str) -> Result<ChatResponse, AiError> {
        if !self.stopped && self.stop.is_none() {
            return Err(AiError::Malformed {
                provider: provider.to_string(),
            });
        }
        let mut blocks = Vec::new();
        for (_, slot) in self.slots {
            match slot {
                Slot::Text(text) if !text.is_empty() => blocks.push(Block::text(text)),
                Slot::Tool { id, name, json } => {
                    let arguments = if json.trim().is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(&json).unwrap_or(Value::String(json))
                    };
                    blocks.push(Block::ToolCall {
                        id,
                        name,
                        arguments,
                    });
                }
                _ => {}
            }
        }
        let stop = match self.stop.as_deref() {
            Some("end_turn") | Some("stop_sequence") | None => StopReason::EndTurn,
            Some("tool_use") => StopReason::ToolUse,
            Some("max_tokens") => StopReason::MaxTokens,
            Some("refusal") => StopReason::Refusal,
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
