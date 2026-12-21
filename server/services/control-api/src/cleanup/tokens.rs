//! The single-use confirmations of `POST /v1/cleanup/prepare`, kept in memory: a restart of
//! the service cancels every one of them, which is the safe direction.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};
use server_common::api::CleanupTarget;
use server_common::ids::new_event_id;
use tokio::sync::Mutex as AsyncMutex;

use super::error::CleanupError;

pub(crate) const TOKEN_TTL: SignedDuration = SignedDuration::from_mins(10);

#[derive(Debug, Clone)]
struct Issued {
    actor: String,
    targets: BTreeSet<CleanupTarget>,
    expires_at: Timestamp,
}

/// What `AppState` holds: the tokens, and the lock that lets one cleanup run at a time.
#[derive(Default)]
pub(crate) struct CleanupGate {
    pub(crate) running: AsyncMutex<()>,
    tokens: Mutex<HashMap<String, Issued>>,
}

impl CleanupGate {
    fn tokens(&self) -> std::sync::MutexGuard<'_, HashMap<String, Issued>> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new token for `actor` and exactly `targets`; expired ones are forgotten on the way.
    pub(crate) fn issue(
        &self,
        actor: &str,
        targets: BTreeSet<CleanupTarget>,
        now: Timestamp,
    ) -> (String, Timestamp) {
        let expires_at = now.checked_add(TOKEN_TTL).unwrap_or(now);
        let token = new_event_id();
        let mut tokens = self.tokens();
        tokens.retain(|_, issued| issued.expires_at > now);
        tokens.insert(
            token.clone(),
            Issued {
                actor: actor.to_string(),
                targets,
                expires_at,
            },
        );
        (token, expires_at)
    }

    /// The targets a token stands for, without spending it: a mistyped phrase may be tried
    /// again until the token expires.
    pub(crate) fn peek(
        &self,
        token: &str,
        actor: &str,
        now: Timestamp,
    ) -> Result<BTreeSet<CleanupTarget>, CleanupError> {
        let tokens = self.tokens();
        let issued = tokens.get(token).ok_or(CleanupError::UnknownToken)?;
        if issued.actor != actor {
            return Err(CleanupError::ForeignToken);
        }
        if issued.expires_at <= now {
            return Err(CleanupError::ExpiredToken);
        }
        Ok(issued.targets.clone())
    }

    /// Spends the token. The same checks as [`Self::peek`], so a token spent between the two
    /// calls is refused here.
    pub(crate) fn spend(
        &self,
        token: &str,
        actor: &str,
        now: Timestamp,
    ) -> Result<BTreeSet<CleanupTarget>, CleanupError> {
        let targets = self.peek(token, actor, now)?;
        self.tokens().remove(token);
        Ok(targets)
    }

    #[cfg(test)]
    pub(crate) fn outstanding(&self) -> usize {
        self.tokens().len()
    }
}
