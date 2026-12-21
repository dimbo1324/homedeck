//! Which model may see which chat (spec F-LLM-4): when a task touches at least one chat
//! marked `local_only`, its model is local, whatever the caller asked for.
//!
//! The check lives here, once, rather than on the conscience of each service. It is a
//! type boundary, not a convention (`.ai/universal/04`): [`crate::llm::LlmClient`] accepts
//! only a [`CheckedAlias`], and the only way to make one is [`check`]. Behind LiteLLM a
//! cloud model and a local one share one address, so the host cannot tell them apart; the
//! alias is the guarantee.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::error::{CommonError, Result};

/// The model aliases LiteLLM serves (spec F-LLM-2); the concrete models are in
/// `deploy/litellm/config.yaml` and change without touching code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelAlias {
    /// Ollama on the GPU: classification, extraction, picture descriptions, topic labels.
    #[serde(rename = "local-small")]
    LocalSmall,
    /// The free cloud chain, ending in `local-small`: answers and digests.
    #[serde(rename = "smart")]
    Smart,
    /// What `smart` becomes for a task that touches a `local_only` chat.
    #[serde(rename = "smart-local")]
    SmartLocal,
    /// The free cloud chain of small models: what `local-small` becomes on a machine that
    /// serves no local model.
    #[serde(rename = "small")]
    Small,
}

impl ModelAlias {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalSmall => "local-small",
            Self::Smart => "smart",
            Self::SmartLocal => "smart-local",
            Self::Small => "small",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "local-small" => Some(Self::LocalSmall),
            "smart" => Some(Self::Smart),
            "smart-local" => Some(Self::SmartLocal),
            "small" => Some(Self::Small),
            _ => None,
        }
    }

    pub fn is_local(self) -> bool {
        matches!(self, Self::LocalSmall | Self::SmartLocal)
    }

    /// The local alias of the same size.
    fn local(self) -> Self {
        match self {
            Self::Smart | Self::SmartLocal => Self::SmartLocal,
            Self::Small | Self::LocalSmall => Self::LocalSmall,
        }
    }

    /// The cloud alias of the same size.
    fn cloud(self) -> Self {
        match self {
            Self::Smart | Self::SmartLocal => Self::Smart,
            Self::Small | Self::LocalSmall => Self::Small,
        }
    }
}

/// The chats a task reads.
#[derive(Debug, Clone)]
pub enum Scope {
    /// Exactly these chats.
    Chats(Vec<i64>),
    /// Every chat of the archive (an unfiltered question, a digest over all chats).
    AllChats,
}

/// Answers "is any of these chats local only?" from the database.
#[async_trait]
pub trait LocalOnlyLookup: Send + Sync {
    async fn any_local_only(&self, chat_ids: &[i64]) -> Result<bool>;
    async fn any_local_only_anywhere(&self) -> Result<bool>;
}

/// An alias that passed [`check`]. Its field is private: nothing outside this module can
/// build one, so no model call can skip the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckedAlias {
    alias: ModelAlias,
}

impl CheckedAlias {
    pub fn alias(self) -> ModelAlias {
        self.alias
    }

    pub fn as_str(self) -> &'static str {
        self.alias.as_str()
    }

    /// Whom to ask instead when the spending guard refused a call: the local alias of the same
    /// size, or, where no local model runs, `small` for `smart`. It needs no new check: only a
    /// task already allowed to reach the cloud has a cloud alias, so the step down never widens
    /// who reads a chat. `None` when nothing is left below this alias.
    pub fn degraded_for(self, local_model: bool) -> Option<Self> {
        let alias = match self.alias {
            alias if alias.is_local() => return None,
            alias if local_model => alias.local(),
            ModelAlias::Smart => ModelAlias::Small,
            _ => return None,
        };
        Some(Self { alias })
    }

    /// A task that reads no chat at all (a prompt about the owner's own interests profile):
    /// nothing private is in it, so the requested alias stands, or its cloud twin where no
    /// local model runs.
    pub fn without_chat_data(alias: ModelAlias) -> Self {
        let local_model = crate::machine::current().local_model;
        Self {
            alias: if alias.is_local() && !local_model {
                alias.cloud()
            } else {
                alias
            },
        }
    }
}

/// The alias a task may use. A lookup that fails refuses the call rather than guessing: a
/// wrong guess sends a private chat to a cloud provider.
///
/// | Asked | A `local_only` chat in scope | Local model | Result |
/// |---|---|---|---|
/// | local | — | yes | the alias asked for, no lookup |
/// | any | yes | yes | the local alias of that size |
/// | any | yes | no | [`CommonError::LocalModelUnavailable`] |
/// | any | no | — | the alias asked for; a local one becomes its cloud twin without a local model |
pub async fn check(
    requested: ModelAlias,
    scope: &Scope,
    lookup: &dyn LocalOnlyLookup,
) -> Result<CheckedAlias> {
    check_for(
        crate::machine::current().local_model,
        requested,
        scope,
        lookup,
    )
    .await
}

/// [`check`] for a machine that is told whether it serves a local model: what the callers
/// that hold that fact themselves (so a test can choose the machine) go through.
pub async fn check_for(
    local_model: bool,
    requested: ModelAlias,
    scope: &Scope,
    lookup: &dyn LocalOnlyLookup,
) -> Result<CheckedAlias> {
    if requested.is_local() && local_model {
        return Ok(CheckedAlias { alias: requested });
    }
    let touches_local_only = match scope {
        Scope::Chats(chat_ids) if chat_ids.is_empty() => {
            return Err(CommonError::Privacy(
                "an empty chat scope is ambiguous; use Scope::AllChats".to_string(),
            ));
        }
        Scope::Chats(chat_ids) => lookup.any_local_only(chat_ids).await,
        Scope::AllChats => lookup.any_local_only_anywhere().await,
    }
    .map_err(|error| CommonError::Privacy(format!("local_only lookup failed: {error}")))?;
    let alias = match (touches_local_only, local_model) {
        (true, true) => requested.local(),
        (true, false) => return Err(CommonError::LocalModelUnavailable),
        (false, true) => requested,
        (false, false) => requested.cloud(),
    };
    Ok(CheckedAlias { alias })
}

#[cfg(test)]
mod tests;
