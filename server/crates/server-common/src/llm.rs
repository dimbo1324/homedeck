//! The one door to a language model: LiteLLM's OpenAI-compatible endpoint (spec F-LLM-1).
//!
//! Every call names a [`CheckedAlias`], so the privacy rule of [`crate::privacy`] cannot be
//! skipped. Retries and the fallback chain between providers are LiteLLM's (its router);
//! this client makes one attempt with a timeout and reports what came back. Prompts and
//! answers are never logged; only the alias, the token counts and the time are.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{CommonError, Result};
use crate::logging::{note, observe};
use crate::privacy::CheckedAlias;
use crate::secret::SecretString;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    pub fn system(text: impl Into<String>) -> Self {
        Self::plain("system", text)
    }
    pub fn user(text: impl Into<String>) -> Self {
        Self::plain("user", text)
    }
    pub fn assistant(text: impl Into<String>) -> Self {
        Self::plain("assistant", text)
    }
    pub fn tool(call_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            role: "tool".to_string(),
            content: Some(text.into()),
            tool_calls: None,
            tool_call_id: Some(call_id.into()),
        }
    }
    fn plain(role: &str, text: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: Some(text.into()),
            tool_calls: None,
            tool_call_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: ToolCallFunction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallFunction {
    pub name: String,
    /// A JSON document as a string, as the protocol sends it.
    pub arguments: String,
}

/// A request without the model, which the client fills from the checked alias.
#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    pub messages: Vec<ChatMessage>,
    /// OpenAI-style tool definitions (`{"type":"function","function":{...}}`).
    pub tools: Vec<Value>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    /// Ask for a JSON object (`response_format: {"type":"json_object"}`).
    pub json: bool,
    /// Tags for LiteLLM's spend log, e.g. `["service:agent", "task:ask"]`; `/usage` groups by them.
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ChatResponse {
    pub message: ChatMessage,
    /// The concrete model that answered, as LiteLLM reports it.
    pub model: String,
    pub finish_reason: Option<String>,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub elapsed: Duration,
}

impl ChatResponse {
    pub fn text(&self) -> &str {
        self.message.content.as_deref().unwrap_or("")
    }
}

#[derive(Clone)]
pub struct LlmClient {
    http: reqwest::Client,
    base_url: String,
    key: SecretString,
}

impl LlmClient {
    pub fn new(base_url: &str, key: SecretString, timeout: Duration) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| CommonError::Llm(error.to_string()))?;
        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            key,
        })
    }

    pub async fn chat(&self, alias: CheckedAlias, request: ChatRequest) -> Result<ChatResponse> {
        let span = crate::process!(
            "llm.chat",
            alias = alias.as_str(),
            messages = request.messages.len()
        );
        observe(span, self.send(alias, request)).await
    }

    async fn send(&self, alias: CheckedAlias, request: ChatRequest) -> Result<ChatResponse> {
        let mut body = serde_json::json!({
            "model": alias.as_str(),
            "messages": request.messages,
        });
        if !request.tools.is_empty() {
            body["tools"] = Value::Array(request.tools);
            body["tool_choice"] = Value::String("auto".to_string());
        }
        if let Some(temperature) = request.temperature {
            body["temperature"] = serde_json::json!(temperature);
        }
        if let Some(max_tokens) = request.max_tokens {
            body["max_tokens"] = serde_json::json!(max_tokens);
        }
        if request.json {
            body["response_format"] = serde_json::json!({ "type": "json_object" });
        }
        if !request.tags.is_empty() {
            body["metadata"] = serde_json::json!({ "tags": request.tags });
        }

        let started = Instant::now();
        let response = self
            .http
            .post(format!("{}/v1/chat/completions", self.base_url))
            .bearer_auth(self.key.expose())
            .json(&body)
            .send()
            .await
            .map_err(|error| CommonError::Llm(transport_reason(&error)))?;
        let status = response.status();
        if !status.is_success() {
            return Err(CommonError::Llm(format!(
                "LiteLLM answered {status} for alias {}",
                alias.as_str()
            )));
        }
        let wire: WireResponse = response
            .json()
            .await
            .map_err(|error| CommonError::Llm(format!("unreadable answer: {error}")))?;
        let choice = wire
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| CommonError::Llm("an answer without choices".to_string()))?;
        let usage = wire.usage.unwrap_or_default();
        let elapsed = started.elapsed();
        note("model", wire.model.as_str());
        note("prompt_tokens", usage.prompt_tokens);
        note("completion_tokens", usage.completion_tokens);
        note(
            "finish_reason",
            choice.finish_reason.as_deref().unwrap_or("unknown"),
        );
        Ok(ChatResponse {
            message: choice.message,
            model: wire.model,
            finish_reason: choice.finish_reason,
            prompt_tokens: usage.prompt_tokens,
            completion_tokens: usage.completion_tokens,
            elapsed,
        })
    }

    /// A one-shot completion expected to return a JSON object, parsed into `T`. A reply that
    /// wraps the object in a Markdown fence is accepted; anything else is an error.
    pub async fn chat_json<T: serde::de::DeserializeOwned>(
        &self,
        alias: CheckedAlias,
        mut request: ChatRequest,
    ) -> Result<(T, ChatResponse)> {
        request.json = true;
        let response = self.chat(alias, request).await?;
        let text = strip_fence(response.text());
        let value = serde_json::from_str(text).map_err(|error| {
            CommonError::Llm(format!("the model's JSON did not parse: {error}"))
        })?;
        Ok((value, response))
    }
}

fn strip_fence(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(inner) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let inner = inner.strip_prefix("json").unwrap_or(inner);
    inner.strip_suffix("```").unwrap_or(inner).trim()
}

fn transport_reason(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "LiteLLM did not answer in time".to_string()
    } else if error.is_connect() {
        "LiteLLM is not reachable".to_string()
    } else {
        "transport error talking to LiteLLM".to_string()
    }
}

#[derive(Deserialize)]
struct WireResponse {
    #[serde(default)]
    model: String,
    choices: Vec<WireChoice>,
    usage: Option<WireUsage>,
}

#[derive(Deserialize)]
struct WireChoice {
    message: ChatMessage,
    finish_reason: Option<String>,
}

#[derive(Deserialize, Default)]
struct WireUsage {
    #[serde(default)]
    prompt_tokens: u32,
    #[serde(default)]
    completion_tokens: u32,
}

#[cfg(test)]
mod tests;
