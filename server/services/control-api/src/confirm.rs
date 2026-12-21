//! Single-use confirmations kept in memory, shared by the owner's two-step actions (the
//! cleanup, the storage switch): a token is issued for one actor and one payload, may be
//! looked at without being spent, and is spent once. A restart cancels every one of them,
//! which is the safe direction.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::{SignedDuration, Timestamp};
use server_common::ids::new_event_id;

pub(crate) const TOKEN_TTL: SignedDuration = SignedDuration::from_mins(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenError {
    Unknown,
    Expired,
    Foreign,
}

#[derive(Debug, Clone)]
struct Issued<T> {
    actor: String,
    payload: T,
    expires_at: Timestamp,
}

pub(crate) struct Confirmations<T> {
    tokens: Mutex<HashMap<String, Issued<T>>>,
}

impl<T> Default for Confirmations<T> {
    fn default() -> Self {
        Self {
            tokens: Mutex::new(HashMap::new()),
        }
    }
}

impl<T: Clone> Confirmations<T> {
    fn tokens(&self) -> MutexGuard<'_, HashMap<String, Issued<T>>> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new token for `actor` and exactly `payload`; expired ones are forgotten on the way.
    pub(crate) fn issue(&self, actor: &str, payload: T, now: Timestamp) -> (String, Timestamp) {
        let expires_at = now.checked_add(TOKEN_TTL).unwrap_or(now);
        let token = new_event_id();
        let mut tokens = self.tokens();
        tokens.retain(|_, issued| issued.expires_at > now);
        tokens.insert(
            token.clone(),
            Issued {
                actor: actor.to_string(),
                payload,
                expires_at,
            },
        );
        (token, expires_at)
    }

    /// What a token stands for, without spending it.
    pub(crate) fn peek(&self, token: &str, actor: &str, now: Timestamp) -> Result<T, TokenError> {
        let tokens = self.tokens();
        let issued = tokens.get(token).ok_or(TokenError::Unknown)?;
        if issued.actor != actor {
            return Err(TokenError::Foreign);
        }
        if issued.expires_at <= now {
            return Err(TokenError::Expired);
        }
        Ok(issued.payload.clone())
    }

    /// Spends the token: the same checks as [`Self::peek`], so one spent between the two calls
    /// is refused here.
    pub(crate) fn spend(&self, token: &str, actor: &str, now: Timestamp) -> Result<T, TokenError> {
        let payload = self.peek(token, actor, now)?;
        self.tokens().remove(token);
        Ok(payload)
    }

    #[cfg(test)]
    pub(crate) fn outstanding(&self) -> usize {
        self.tokens().len()
    }
}

#[cfg(test)]
mod tests;
