use super::*;

fn now() -> Timestamp {
    "2026-12-21T12:00:00Z".parse().unwrap()
}

#[test]
fn a_token_stands_for_its_payload_and_its_actor_only() {
    let gate = Confirmations::<u32>::default();
    let (token, expires_at) = gate.issue("tg:1", 2, now());
    assert_eq!(expires_at, now() + TOKEN_TTL);
    assert_eq!(gate.peek(&token, "tg:1", now()), Ok(2));
    assert_eq!(gate.peek(&token, "cli", now()), Err(TokenError::Foreign));
    assert_eq!(gate.spend(&token, "tg:1", now()), Ok(2));
}

#[test]
fn a_token_works_once_and_expires() {
    let gate = Confirmations::<u32>::default();
    let (token, expires_at) = gate.issue("cli", 3, now());
    assert_eq!(
        gate.peek(&token, "cli", expires_at),
        Err(TokenError::Expired)
    );
    gate.spend(&token, "cli", now()).unwrap();
    assert_eq!(gate.spend(&token, "cli", now()), Err(TokenError::Unknown));
}

#[test]
fn peeking_does_not_spend_and_old_tokens_are_forgotten_on_issue() {
    let gate = Confirmations::<u32>::default();
    let (first, _) = gate.issue("cli", 1, now());
    gate.peek(&first, "cli", now()).unwrap();
    assert_eq!(gate.outstanding(), 1);
    let later = now() + TOKEN_TTL + SignedDuration::from_secs(1);
    gate.issue("cli", 2, later);
    assert_eq!(gate.outstanding(), 1);
}
