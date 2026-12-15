//! `api_hash` and the one place it is allowed to live.
//!
//! The value comes from my.telegram.org and belongs to the person using the program, so it
//! is never a constant of this build (D8). `api_id` is an ordinary number and sits in
//! `telegram.json`; `api_hash` is a password in all but name, so it goes into the OS
//! credential store — Windows Credential Manager, macOS Keychain, Linux Secret Service —
//! and nowhere else: not the settings file, not the session database, not a log line, not
//! an error text, not an export.
//!
//! Nothing here returns the value to a caller that only needs to know whether one exists;
//! [`has_api_hash`] answers that question without exposing the secret, so the interface can
//! render its state without the hash ever crossing the IPC boundary.

use std::sync::Once;

use keyring::Entry;

use crate::error::{Result, TelegramError};
use crate::secret::SecretString;

/// The credential-store service name. Stable: changing it orphans every stored hash.
const SERVICE: &str = "homedeck";

/// The account name under [`SERVICE`]. Distinct from every AI provider's account, which is
/// the provider id, so a Telegram hash can never be read as an API key.
const ACCOUNT: &str = "telegram-api-hash";

static STORE_READY: Once = Once::new();

/// Installs the credential store once, for the same reason `homedeck_ai_api::keys` does:
/// `keyring` 4.1.5 lets the threads that lose its initialisation race fall through without
/// waiting and report `NoDefaultStore`. Two concurrent first calls — signing in while the
/// wizard renders its status — are enough to produce it.
fn ensure_store() {
    STORE_READY.call_once(|| {
        let _ = Entry::new(SERVICE, "store-initialisation");
    });
}

fn entry_in(service: &str, account: &str) -> Result<Entry> {
    ensure_store();
    Entry::new(service, account).map_err(|error| TelegramError::CredentialStore {
        message: error.to_string(),
    })
}

fn entry() -> Result<Entry> {
    entry_in(SERVICE, ACCOUNT)
}

/// Store `value`, replacing any existing hash.
pub fn store_api_hash(value: &str) -> Result<()> {
    entry()?
        .set_password(value)
        .map_err(|error| TelegramError::CredentialStore {
            message: error.to_string(),
        })
}

/// Read the stored hash. `Ok(None)` means none was ever stored; an error means the store
/// itself could not be reached, which the caller reports differently.
pub fn load_api_hash() -> Result<Option<SecretString>> {
    read_in(SERVICE, ACCOUNT)
}

fn read_in(service: &str, account: &str) -> Result<Option<SecretString>> {
    match entry_in(service, account)?.get_password() {
        Ok(value) => Ok(Some(SecretString::new(value))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(TelegramError::CredentialStore {
            message: error.to_string(),
        }),
    }
}

/// Whether a hash is stored, without reading it out.
///
/// A store failure reads as "no hash": the caller uses this to decide whether to offer the
/// sign-in form, and a broken store means signing in cannot work anyway.
pub fn has_api_hash() -> bool {
    matches!(load_api_hash(), Ok(Some(_)))
}

/// Remove the stored hash. Deleting one that is not there is success, not an error.
pub fn clear_api_hash() -> Result<()> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(TelegramError::CredentialStore {
            message: error.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An account unique to one test: the real credential store is machine-global shared
    /// state and cargo runs tests in parallel.
    fn test_account(case: &str) -> String {
        format!("homedeck-test-telegram-{}-{case}", std::process::id())
    }

    /// See `homedeck_ai_api::keys`: a headless Linux CI container has no store, so the
    /// tests that assert about one skip and say so rather than failing the container.
    fn require_store(test: &str) -> bool {
        if !matches!(
            read_in(SERVICE, &test_account("availability")),
            Err(TelegramError::CredentialStore { .. })
        ) {
            return true;
        }
        eprintln!("{test}: skipped — this machine has no usable credential store");
        false
    }

    #[test]
    fn a_missing_hash_reads_as_none_rather_than_as_a_failure() {
        if !require_store("a_missing_hash_reads_as_none_rather_than_as_a_failure") {
            return;
        }
        let account = test_account("missing");
        let _ = entry_in(SERVICE, &account).map(|entry| entry.delete_credential());
        assert!(read_in(SERVICE, &account).unwrap().is_none());
    }

    #[test]
    fn a_stored_hash_round_trips_and_can_be_removed() {
        if !require_store("a_stored_hash_round_trips_and_can_be_removed") {
            return;
        }
        let account = test_account("round-trip");
        let entry = match entry_in(SERVICE, &account) {
            Ok(entry) => entry,
            Err(_) => return,
        };
        if entry.set_password("test-hash").is_err() {
            return;
        }
        let loaded = read_in(SERVICE, &account).unwrap().unwrap();
        assert_eq!(loaded.expose(), "test-hash");
        assert_eq!(format!("{loaded:?}"), "SecretString(***)");

        assert!(entry.delete_credential().is_ok());
        assert!(read_in(SERVICE, &account).unwrap().is_none());
    }

    #[test]
    fn clearing_a_hash_that_is_not_there_succeeds() {
        if !require_store("clearing_a_hash_that_is_not_there_succeeds") {
            return;
        }
        // The public function targets the fixed account; that account belongs to the
        // machine's real user, so the test only reads it to prove the call tolerates an
        // absent entry on a machine that never signed in.
        if load_api_hash().unwrap().is_none() {
            assert!(clear_api_hash().is_ok());
        }
    }
}
