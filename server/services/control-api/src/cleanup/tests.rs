use std::collections::BTreeSet;

use jiff::{SignedDuration, Timestamp};
use pretty_assertions::assert_eq;
use server_common::api::CleanupTarget;

use super::error::CleanupError;
use super::tokens::CleanupGate;
use super::{Caller, require_owner};
use crate::confirm::TOKEN_TTL;

fn now() -> Timestamp {
    "2026-12-21T12:00:00Z".parse().unwrap()
}

fn targets(list: &[CleanupTarget]) -> BTreeSet<CleanupTarget> {
    list.iter().copied().collect()
}

fn caller(actor: &str, channel: &str) -> Caller {
    Caller {
        actor: actor.to_string(),
        channel: channel.to_string(),
    }
}

#[test]
fn a_token_stands_for_exactly_the_targets_it_was_issued_for() {
    let gate = CleanupGate::default();
    let chosen = targets(&[CleanupTarget::Logs, CleanupTarget::Backups]);
    let (token, expires_at) = gate.issue("tg:1", chosen.clone(), now());
    assert_eq!(expires_at, now() + TOKEN_TTL);
    assert_eq!(gate.peek(&token, "tg:1", now()).unwrap(), chosen);
    assert_eq!(gate.spend(&token, "tg:1", now()).unwrap(), chosen);
}

#[test]
fn a_token_works_once() {
    let gate = CleanupGate::default();
    let (token, _) = gate.issue("cli", targets(&[CleanupTarget::Exports]), now());
    gate.spend(&token, "cli", now()).unwrap();
    assert!(matches!(
        gate.spend(&token, "cli", now()),
        Err(CleanupError::UnknownToken)
    ));
    assert!(matches!(
        gate.peek(&token, "cli", now()),
        Err(CleanupError::UnknownToken)
    ));
}

#[test]
fn peeking_does_not_spend_so_a_mistyped_phrase_can_be_tried_again() {
    let gate = CleanupGate::default();
    let (token, _) = gate.issue("cli", targets(&CleanupTarget::ALL), now());
    gate.peek(&token, "cli", now()).unwrap();
    gate.peek(&token, "cli", now()).unwrap();
    assert_eq!(gate.outstanding(), 1);
}

#[test]
fn an_unknown_token_is_refused() {
    let gate = CleanupGate::default();
    assert!(matches!(
        gate.peek("nope", "cli", now()),
        Err(CleanupError::UnknownToken)
    ));
}

#[test]
fn a_token_is_refused_for_another_actor_and_stays_valid_for_its_own() {
    let gate = CleanupGate::default();
    let (token, _) = gate.issue("tg:1", targets(&[CleanupTarget::Logs]), now());
    assert!(matches!(
        gate.spend(&token, "tg:2", now()),
        Err(CleanupError::ForeignToken)
    ));
    assert!(gate.spend(&token, "tg:1", now()).is_ok());
}

#[test]
fn a_token_expires_after_ten_minutes_to_the_second() {
    let gate = CleanupGate::default();
    let (token, _) = gate.issue("cli", targets(&[CleanupTarget::Logs]), now());
    let just_before = now() + (TOKEN_TTL - SignedDuration::from_secs(1));
    assert!(gate.peek(&token, "cli", just_before).is_ok());
    let at_expiry = now() + TOKEN_TTL;
    assert!(matches!(
        gate.peek(&token, "cli", at_expiry),
        Err(CleanupError::ExpiredToken)
    ));
    assert_eq!(TOKEN_TTL, SignedDuration::from_mins(10));
}

#[test]
fn issuing_forgets_the_tokens_that_expired() {
    let gate = CleanupGate::default();
    gate.issue("cli", targets(&[CleanupTarget::Logs]), now());
    gate.issue("cli", targets(&[CleanupTarget::Logs]), now());
    assert_eq!(gate.outstanding(), 2);
    gate.issue("cli", targets(&[CleanupTarget::Logs]), now() + TOKEN_TTL);
    assert_eq!(gate.outstanding(), 1);
}

#[test]
fn two_tokens_never_share_a_value() {
    let gate = CleanupGate::default();
    let (first, _) = gate.issue("cli", targets(&[CleanupTarget::Logs]), now());
    let (second, _) = gate.issue("cli", targets(&[CleanupTarget::Logs]), now());
    assert_ne!(first, second);
}

#[test]
fn only_the_bot_and_hdctl_may_clean_up() {
    assert!(require_owner(&caller("tg:42", "bot")).is_ok());
    assert!(require_owner(&caller("cli", "cli")).is_ok());
    for (actor, channel) in [
        ("mcp", "mcp"),
        ("system", "scheduler"),
        ("tg:42", "api"),
        ("tg:42", "mcp"),
        ("mcp", "bot"),
        ("cli", "api"),
        ("agent", "api"),
    ] {
        assert!(
            matches!(
                require_owner(&caller(actor, channel)),
                Err(CleanupError::NotOwner)
            ),
            "{actor} over {channel}"
        );
    }
}
