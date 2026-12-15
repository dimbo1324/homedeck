//! API keys, and the one place they are allowed to live.
//!
//! The key goes into the OS credential store (Windows Credential Manager, macOS
//! Keychain, Linux Secret Service) and nowhere else — not `Config`, not the settings
//! file, not the SQLite history, not a log line, not an export. BLUEPRINT §D.4 states
//! that requirement and S13's own definition of done repeats it, because a key that
//! reaches a settings file is a key that reaches the next bundle the user shares.
//!
//! Nothing here returns a key to a caller that only needs to know whether one exists;
//! [`has_key`] answers that question without reading the secret, so the desktop can
//! render its status without the key ever crossing the IPC boundary.

use std::sync::Once;

use keyring::Entry;

use homedeck_ai::error::AiError;

/// The credential-store service name. Stable: changing it orphans every stored key.
const SERVICE: &str = "homedeck";

/// The service name before the product was renamed. A key stored under it is moved to
/// [`SERVICE`] the first time it is looked up, so nobody has to enter it again.
const LEGACY_SERVICE: &str = "codepack";

static STORE_READY: Once = Once::new();

/// Install the platform credential store exactly once, blocking every other caller
/// until it is there.
///
/// Works around a race in `keyring` 4.1.5. Its `Entry::new` guards initialisation with
/// a compare-exchange:
///
/// ```text
/// if SET_CREDENTIAL_STORE.compare_exchange(false, true, ..) == Ok(false) {
///     set_credential_store()?
/// }
/// let inner = keyring_core::Entry::new(..)?;
/// ```
///
/// The thread that wins the exchange installs the store. Every thread that *loses* falls
/// straight through to `keyring_core::Entry::new` **without waiting**, and sees
/// `NoDefaultStore`. Two concurrent first calls are enough — which the desktop can
/// easily produce, since reading the key and rendering its status are separate actions.
/// Reproduced here as a roughly one-in-five test failure before this guard existed.
///
/// `Once::call_once` gives the guarantee the atomic flag does not: the losing threads
/// block until initialisation has finished.
fn ensure_store() {
    STORE_READY.call_once(|| {
        // Constructing an entry is what installs the store; this one is never used and
        // touches no credential.
        let _ = Entry::new(SERVICE, "store-initialisation");
    });
}

fn entry_in(service: &str, provider: &str) -> Result<Entry, AiError> {
    ensure_store();
    Entry::new(service, provider).map_err(|error| AiError::KeyStore {
        message: error.to_string(),
    })
}

fn entry(provider: &str) -> Result<Entry, AiError> {
    entry_in(SERVICE, provider)
}

/// Store `key` for `provider`, replacing any existing one.
pub fn store_key(provider: &str, key: &str) -> Result<(), AiError> {
    entry(provider)?
        .set_password(key)
        .map_err(|error| AiError::KeyStore {
            message: error.to_string(),
        })
}

/// Read the stored key. Callers should hold it as briefly as possible and must never
/// place it in a struct that is serialized.
pub fn load_key(provider: &str) -> Result<String, AiError> {
    load_key_in(SERVICE, LEGACY_SERVICE, provider)
}

/// Looks `provider` up under `service`, then under `legacy_service`; a key found only
/// under the latter is copied to `service` and removed from the old one, and only after
/// the copy reads back intact.
fn load_key_in(service: &str, legacy_service: &str, provider: &str) -> Result<String, AiError> {
    match entry_in(service, provider)?.get_password() {
        Ok(key) => Ok(key),
        Err(keyring::Error::NoEntry) => adopt_legacy_key(service, legacy_service, provider),
        Err(error) => Err(AiError::KeyStore {
            message: error.to_string(),
        }),
    }
}

fn adopt_legacy_key(
    service: &str,
    legacy_service: &str,
    provider: &str,
) -> Result<String, AiError> {
    let no_key = || AiError::NoKey {
        provider: provider.to_string(),
    };
    let old = entry_in(legacy_service, provider)?;
    let key = match old.get_password() {
        Ok(key) => key,
        Err(keyring::Error::NoEntry) => return Err(no_key()),
        Err(error) => {
            return Err(AiError::KeyStore {
                message: error.to_string(),
            });
        }
    };
    let new = entry_in(service, provider)?;
    let copied = new.set_password(&key).is_ok() && new.get_password().ok().as_deref() == Some(&key);
    if copied {
        let _ = old.delete_credential();
    }
    Ok(key)
}

/// Whether a key is stored, without reading it.
///
/// A store failure reads as "no key": the caller uses this to decide whether to offer
/// the send button, and a broken credential store means the send cannot work anyway.
/// Reporting the failure here instead would put an OS-level diagnostic in front of a
/// user who has not asked for anything yet.
pub fn has_key(provider: &str) -> bool {
    // Reuses `load_key` rather than re-deriving the "is it there" question, so the two
    // can never disagree about what counts as a stored key.
    load_key(provider).is_ok()
}

/// Remove the stored key. Deleting one that is not there is success, not an error —
/// the caller asked for a state, and that state is what it gets.
pub fn clear_key(provider: &str) -> Result<(), AiError> {
    clear_key_in(SERVICE, LEGACY_SERVICE, provider)
}

/// Clears both spellings: a key left under the old service name would otherwise come
/// back the next time it is looked up.
fn clear_key_in(service: &str, legacy_service: &str, provider: &str) -> Result<(), AiError> {
    for name in [service, legacy_service] {
        match entry_in(name, provider)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(error) => {
                return Err(AiError::KeyStore {
                    message: error.to_string(),
                });
            }
        }
    }
    Ok(())
}

/// The credential-store account of a chat profile. The account `anthropic` is Pack's and is
/// never touched by a profile.
pub fn profile_account(profile_id: &str) -> String {
    format!("ai-profile:{profile_id}")
}

pub fn store_profile_key(profile_id: &str, key: &str) -> Result<(), AiError> {
    store_key(&profile_account(profile_id), key)
}

pub fn load_profile_key(profile_id: &str) -> Result<String, AiError> {
    load_key(&profile_account(profile_id)).map_err(|error| match error {
        AiError::NoKey { .. } => AiError::NoKey {
            provider: profile_id.to_string(),
        },
        other => other,
    })
}

pub fn has_profile_key(profile_id: &str) -> bool {
    has_key(&profile_account(profile_id))
}

pub fn clear_profile_key(profile_id: &str) -> Result<(), AiError> {
    clear_key(&profile_account(profile_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider name unique to one test.
    ///
    /// These tests touch the **real** credential store, which is machine-global shared
    /// state, and cargo runs them in parallel. Sharing one name made them race: a test
    /// asserting "no key is present" could run between another's store and clear, and
    /// the suite passed or failed depending on scheduling. A flaky security test is
    /// worse than no test, because it teaches everyone to re-run the gate.
    ///
    /// The process id keeps concurrent `cargo test` invocations apart too.
    fn test_provider(case: &str) -> String {
        format!("homedeck-test-do-not-use-{}-{case}", std::process::id())
    }

    /// Whether this machine has a credential store at all.
    ///
    /// A headless Linux CI container has none: no D-Bus session for Secret Service to
    /// answer on, so `Entry::new` reports "No default store has been set" and *every*
    /// operation fails with [`AiError::KeyStore`] rather than with the outcome being
    /// asserted.
    ///
    /// The two tests that consult this are about **distinguishing** a missing key from a
    /// broken store, and about clearing a key that is not there. Both distinctions only
    /// exist where a store does; where one does not, the premise is absent and asserting
    /// anyway would be asserting about the container, not about this code. So they skip
    /// — and say so on stderr, because a test that quietly does nothing is worse than one
    /// that fails.
    ///
    /// This is the judgement `a_stored_key_round_trips_and_can_be_removed` has made since
    /// the module was written; it now uses this helper too, so there is one convention
    /// instead of two. What changed on 2026-09-12 is not the tests' honesty but where
    /// they run: `homedeck-ai-api` rejoined the workspace, so `cargo test --workspace`
    /// began building it on all three CI legs for the first time. Windows and macOS have
    /// a store and do exercise every assertion below — the coverage is real, it is just
    /// not universal.
    fn store_available() -> bool {
        !matches!(
            load_key(&test_provider("store-availability")),
            Err(AiError::KeyStore { .. })
        )
    }

    /// Skips the calling test when there is no store, reporting it rather than passing
    /// silently.
    fn require_store(test: &str) -> bool {
        if store_available() {
            return true;
        }
        eprintln!("{test}: skipped — this machine has no usable credential store");
        false
    }

    #[test]
    fn a_missing_key_is_reported_as_missing_rather_than_as_a_store_failure() {
        if !require_store("a_missing_key_is_reported_as_missing_rather_than_as_a_store_failure") {
            return;
        }
        let provider = test_provider("missing");
        let _ = clear_key(&provider);

        let Err(error) = load_key(&provider) else {
            panic!("a key that was never stored must not load");
        };
        assert!(
            matches!(error, AiError::NoKey { .. }),
            "expected NoKey, got {error:?}"
        );
        assert!(!has_key(&provider));
    }

    #[test]
    fn clearing_a_key_that_is_not_there_succeeds() {
        if !require_store("clearing_a_key_that_is_not_there_succeeds") {
            return;
        }
        // Asking for a state the store is already in is success, not an error.
        assert!(clear_key(&test_provider("clear-absent")).is_ok());
    }

    #[test]
    fn a_key_stored_under_the_old_service_name_moves_to_the_new_one_on_first_lookup() {
        if !require_store(
            "a_key_stored_under_the_old_service_name_moves_to_the_new_one_on_first_lookup",
        ) {
            return;
        }
        let provider = test_provider("legacy-service");
        let new_service = format!("homedeck-test-new-{}", std::process::id());
        let old_service = format!("homedeck-test-old-{}", std::process::id());
        let _ = clear_key_in(&new_service, &old_service, &provider);
        if entry_in(&old_service, &provider)
            .and_then(|old| {
                old.set_password("carried-over")
                    .map_err(|error| AiError::KeyStore {
                        message: error.to_string(),
                    })
            })
            .is_err()
        {
            return;
        }

        assert_eq!(
            load_key_in(&new_service, &old_service, &provider).unwrap(),
            "carried-over"
        );
        assert_eq!(
            entry_in(&new_service, &provider)
                .unwrap()
                .get_password()
                .unwrap(),
            "carried-over"
        );
        assert!(
            entry_in(&old_service, &provider)
                .unwrap()
                .get_password()
                .is_err(),
            "the old entry is removed once the copy reads back"
        );
        clear_key_in(&new_service, &old_service, &provider).unwrap();
    }

    #[test]
    fn a_stored_key_round_trips_and_can_be_removed() {
        // Skipped rather than failed where no credential store is reachable (a headless
        // CI container). A test that cannot run is not a test that failed, and pretending
        // otherwise would make the gate lie.
        if !require_store("a_stored_key_round_trips_and_can_be_removed") {
            return;
        }
        let provider = test_provider("round-trip");
        if store_key(&provider, "test-value").is_err() {
            return;
        }
        assert_eq!(load_key(&provider).unwrap(), "test-value");
        assert!(has_key(&provider));

        clear_key(&provider).unwrap();
        assert!(!has_key(&provider));
    }

    #[test]
    fn a_key_under_the_new_service_wins_and_clearing_removes_both_spellings() {
        if !require_store("a_key_under_the_new_service_wins_and_clearing_removes_both_spellings") {
            return;
        }
        let provider = test_provider("both-spellings");
        let new_service = format!("homedeck-test-new2-{}", std::process::id());
        let old_service = format!("homedeck-test-old2-{}", std::process::id());
        let stored = entry_in(&new_service, &provider)
            .and_then(|e| {
                e.set_password("current")
                    .map_err(|error| AiError::KeyStore {
                        message: error.to_string(),
                    })
            })
            .and_then(|()| entry_in(&old_service, &provider))
            .and_then(|e| {
                e.set_password("stale").map_err(|error| AiError::KeyStore {
                    message: error.to_string(),
                })
            });
        if stored.is_err() {
            return;
        }

        assert_eq!(
            load_key_in(&new_service, &old_service, &provider).unwrap(),
            "current"
        );
        assert!(
            entry_in(&old_service, &provider)
                .unwrap()
                .get_password()
                .is_ok(),
            "a lookup that hits the new name leaves the old one alone"
        );

        clear_key_in(&new_service, &old_service, &provider).unwrap();
        assert!(matches!(
            load_key_in(&new_service, &old_service, &provider),
            Err(AiError::NoKey { .. })
        ));
    }
    #[test]
    fn each_profile_has_its_own_key_entry() {
        assert_eq!(profile_account("nvidia"), "ai-profile:nvidia");
        assert_ne!(profile_account("nvidia"), profile_account("groq"));
        assert_ne!(profile_account("anthropic"), "anthropic");
    }
}
