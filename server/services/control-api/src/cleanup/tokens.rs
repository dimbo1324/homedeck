//! The single-use confirmations of `POST /v1/cleanup/prepare`: the shared
//! [`Confirmations`](crate::confirm::Confirmations) for a set of targets, and the lock that
//! lets one cleanup run at a time.

use std::collections::BTreeSet;

use jiff::Timestamp;
use server_common::api::CleanupTarget;
use tokio::sync::Mutex as AsyncMutex;

use super::error::CleanupError;
use crate::confirm::{Confirmations, TokenError};

pub(crate) use crate::confirm::TOKEN_TTL;

impl From<TokenError> for CleanupError {
    fn from(error: TokenError) -> Self {
        match error {
            TokenError::Unknown => Self::UnknownToken,
            TokenError::Expired => Self::ExpiredToken,
            TokenError::Foreign => Self::ForeignToken,
        }
    }
}

/// What `AppState` holds: the tokens, and the lock that lets one cleanup run at a time.
#[derive(Default)]
pub(crate) struct CleanupGate {
    pub(crate) running: AsyncMutex<()>,
    tokens: Confirmations<BTreeSet<CleanupTarget>>,
}

impl CleanupGate {
    pub(crate) fn issue(
        &self,
        actor: &str,
        targets: BTreeSet<CleanupTarget>,
        now: Timestamp,
    ) -> (String, Timestamp) {
        self.tokens.issue(actor, targets, now)
    }

    /// The targets a token stands for, without spending it: a mistyped phrase may be tried
    /// again until the token expires.
    pub(crate) fn peek(
        &self,
        token: &str,
        actor: &str,
        now: Timestamp,
    ) -> Result<BTreeSet<CleanupTarget>, CleanupError> {
        Ok(self.tokens.peek(token, actor, now)?)
    }

    pub(crate) fn spend(
        &self,
        token: &str,
        actor: &str,
        now: Timestamp,
    ) -> Result<BTreeSet<CleanupTarget>, CleanupError> {
        Ok(self.tokens.spend(token, actor, now)?)
    }

    #[cfg(test)]
    pub(crate) fn outstanding(&self) -> usize {
        self.tokens.outstanding()
    }
}
