//! The chat surface of the API path: providers that hold a conversation with tools and a
//! stream. The one-shot `ask` of Pack lives beside it and is untouched.

mod anthropic_chat;
mod finish;
mod openai_compat;
pub mod sse;
mod transport;

#[cfg(test)]
mod tests;

use homedeck_ai::chat::ChatProvider;
use homedeck_ai::error::AiError;
use homedeck_ai::profile::{ProviderKind, ProviderProfile};
use homedeck_core::CancellationToken;
use transport::Transport;

pub use anthropic_chat::AnthropicChat;
pub use openai_compat::OpenAiCompat;

/// The provider a profile describes. The demo profile has no transport and is built by the
/// front end from `homedeck-assistant`.
pub fn provider_for(profile: &ProviderProfile) -> Result<Box<dyn ChatProvider>, AiError> {
    match profile.kind {
        ProviderKind::OpenAiCompatible => Ok(Box::new(OpenAiCompat::new(profile)?)),
        ProviderKind::Anthropic => Ok(Box::new(AnthropicChat::new(profile)?)),
        ProviderKind::Demo => Err(AiError::UnknownProvider {
            provider: profile.id.clone(),
        }),
    }
}

/// The models the provider lists (`GET /models`), which is also a check that the address and
/// the key work.
pub fn list_models(
    profile: &ProviderProfile,
    key: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Vec<String>, AiError> {
    let transport = Transport::new(&profile.id, &profile.model);
    let (url, headers) = match profile.kind {
        ProviderKind::OpenAiCompatible => {
            let provider = OpenAiCompat::new(profile)?;
            (provider.models_url(), provider.headers(key))
        }
        ProviderKind::Anthropic => {
            let provider = AnthropicChat::new(profile)?;
            (provider.models_url(), provider.headers(key))
        }
        ProviderKind::Demo => return Ok(vec![profile.model.clone()]),
    };
    let reply = transport
        .get(&url, &headers, cancel)
        .map_err(|rejected| rejected.error)?;
    let value: serde_json::Value =
        reply
            .into_body()
            .read_json()
            .map_err(|_| AiError::Malformed {
                provider: profile.id.clone(),
            })?;
    let mut ids: Vec<String> = value["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["id"].as_str().map(str::to_string))
        .collect();
    ids.sort();
    Ok(ids)
}
