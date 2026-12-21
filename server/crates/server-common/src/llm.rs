//! The one door to a language model: LiteLLM's OpenAI-compatible endpoint (spec F-LLM-1).
//!
//! Every call names a [`CheckedAlias`], so the privacy rule of [`crate::privacy`] cannot be
//! skipped. Retries and the fallback chain between providers are LiteLLM's (its router);
//! this client makes one attempt with a timeout and reports what came back. Prompts and
//! answers are never logged; only the alias, the token counts and the time are.
//!
//! With a [`Spending`] attached ([`LlmClient::with_spending`]) every call is counted into the
//! day's tokens and a paid alias past its limit is refused with
//! [`CommonError::Spending`] before anything is sent; [`LlmClient::chat_degrading`] is the
//! call for a caller that would rather step down to another alias than fail.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{CommonError, Result};
use crate::logging::{note, observe};
use crate::privacy::CheckedAlias;
use crate::secret::SecretString;
use crate::spending::{ReplyFacts, Spending, estimate_completion_tokens, estimate_prompt_tokens};

const HEADER_FALLBACKS: &str = "x-litellm-attempted-fallbacks";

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
    /// The tokens are an estimate: the gateway sent no usage block.
    pub estimated: bool,
    /// How many other models LiteLLM tried before this one answered; zero when it did not say.
    pub fallbacks: u32,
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
    spending: Option<Spending>,
}

/// A failed attempt: the error for the caller and the gateway's HTTP status when it answered.
struct SendFailure {
    error: CommonError,
    status: Option<u16>,
}

impl SendFailure {
    fn transport(reason: String) -> Self {
        Self {
            error: CommonError::Llm(reason),
            status: None,
        }
    }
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
            spending: None,
        })
    }

    /// Counts every call into the day's tokens and refuses a paid alias past its limit.
    #[must_use]
    pub fn with_spending(mut self, spending: Spending) -> Self {
        self.spending = Some(spending);
        self
    }

    pub async fn chat(&self, alias: CheckedAlias, request: ChatRequest) -> Result<ChatResponse> {
        if let Some(spending) = &self.spending {
            spending.admit(alias.alias()).await?;
        }
        let span = crate::process!(
            "llm.chat",
            alias = alias.as_str(),
            messages = request.messages.len()
        );
        observe(span, self.counted(alias, request)).await
    }

    /// [`chat`](Self::chat) that, when the guard refuses a paid alias, asks the one below it
    /// ([`CheckedAlias::degraded_for`]). The alias that really answered comes back with the
    /// reply, so a caller records the true one. When that one is refused too, or there is none,
    /// the refusal is returned, for the caller to report the step as skipped.
    pub async fn chat_degrading(
        &self,
        alias: CheckedAlias,
        request: ChatRequest,
        local_model: bool,
    ) -> Result<(ChatResponse, CheckedAlias)> {
        match self.chat(alias, request.clone()).await {
            Err(CommonError::Spending(refusal)) => match alias.degraded_for(local_model) {
                Some(below) => {
                    tracing::info!(
                        from = alias.as_str(),
                        to = below.as_str(),
                        "a refused paid call stepped down to another model"
                    );
                    Ok((self.chat(below, request).await?, below))
                }
                None => Err(CommonError::Spending(refusal)),
            },
            other => Ok((other?, alias)),
        }
    }

    /// [`chat_json`](Self::chat_json) with the step down of [`chat_degrading`](Self::chat_degrading).
    pub async fn chat_json_degrading<T: serde::de::DeserializeOwned>(
        &self,
        alias: CheckedAlias,
        mut request: ChatRequest,
        local_model: bool,
    ) -> Result<(T, ChatResponse)> {
        request.json = true;
        let (response, _) = self.chat_degrading(alias, request, local_model).await?;
        let text = strip_fence(response.text());
        let value = serde_json::from_str(text).map_err(|error| {
            CommonError::Llm(format!("the model's JSON did not parse: {error}"))
        })?;
        Ok((value, response))
    }

    async fn counted(&self, alias: CheckedAlias, request: ChatRequest) -> Result<ChatResponse> {
        let prompt_estimate = estimate_prompt_tokens(&request);
        let outcome = self.send(alias, request, prompt_estimate).await;
        if let Some(spending) = &self.spending {
            match &outcome {
                Ok(reply) => {
                    let facts = ReplyFacts {
                        model: reply.model.clone(),
                        tokens_in: u64::from(reply.prompt_tokens),
                        tokens_out: u64::from(reply.completion_tokens),
                        estimated: reply.estimated,
                        fallbacks: reply.fallbacks,
                    };
                    spending.record_reply(alias.alias(), &facts).await;
                }
                Err(failure) => spending.record_failure(alias.alias(), failure.status).await,
            }
        }
        outcome.map_err(|failure| failure.error)
    }

    async fn send(
        &self,
        alias: CheckedAlias,
        request: ChatRequest,
        prompt_estimate: u64,
    ) -> std::result::Result<ChatResponse, SendFailure> {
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
            .map_err(|error| SendFailure::transport(transport_reason(&error)))?;
        let status = response.status();
        if !status.is_success() {
            return Err(SendFailure {
                error: CommonError::Llm(format!(
                    "LiteLLM answered {status} for alias {}",
                    alias.as_str()
                )),
                status: Some(status.as_u16()),
            });
        }
        let fallbacks = response
            .headers()
            .get(HEADER_FALLBACKS)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u32>().ok())
            .unwrap_or(0);
        let wire: WireResponse = response
            .json()
            .await
            .map_err(|error| SendFailure::transport(format!("unreadable answer: {error}")))?;
        let choice = wire
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| SendFailure::transport("an answer without choices".to_string()))?;
        let (prompt_tokens, completion_tokens, estimated) = match wire.usage {
            Some(usage) => (usage.prompt_tokens, usage.completion_tokens, false),
            None => (
                saturating_u32(prompt_estimate),
                saturating_u32(estimate_completion_tokens(&choice.message)),
                true,
            ),
        };
        let elapsed = started.elapsed();
        note("model", wire.model.as_str());
        note("prompt_tokens", prompt_tokens);
        note("completion_tokens", completion_tokens);
        note("estimated", estimated);
        note("fallbacks", fallbacks);
        note(
            "finish_reason",
            choice.finish_reason.as_deref().unwrap_or("unknown"),
        );
        Ok(ChatResponse {
            message: choice.message,
            model: wire.model,
            finish_reason: choice.finish_reason,
            prompt_tokens,
            completion_tokens,
            estimated,
            fallbacks,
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

fn saturating_u32(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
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
