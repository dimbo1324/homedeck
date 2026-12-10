//! Keeping the machine from sleeping while a long job runs. Power settings are never
//! changed, and the display may still turn off.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod child;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use child as platform;
#[cfg(target_os = "macos")]
use child as platform;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
use unsupported as platform;
#[cfg(windows)]
use windows as platform;

use crate::model::SystemError;

#[cfg(any(target_os = "linux", test))]
const REASON_LIMIT: usize = 80;

/// While this value lives, the operating system is asked not to idle into sleep. Dropping
/// it, also while unwinding from a panic, lets go.
#[derive(Debug)]
pub struct KeepAwake {
    _guard: platform::Guard,
}

impl KeepAwake {
    /// `reason` is shown to the user by the OS where it lists the blockers; only the
    /// printable ASCII part of its first 80 characters is passed on.
    pub fn acquire(reason: &str) -> Result<KeepAwake, SystemError> {
        platform::acquire(reason).map(|_guard| KeepAwake { _guard })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod unsupported {
    use crate::model::SystemError;

    #[derive(Debug)]
    pub(super) struct Guard;

    pub(super) fn acquire(_reason: &str) -> Result<Guard, SystemError> {
        Err(SystemError::Unsupported)
    }
}

/// Printable ASCII only, at most [`REASON_LIMIT`] characters, never empty.
#[cfg(any(target_os = "linux", test))]
fn sanitize_reason(reason: &str) -> String {
    let cleaned: String = reason
        .chars()
        .take(REASON_LIMIT)
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect();
    if cleaned.trim().is_empty() {
        "homedeck job".to_owned()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reason_keeps_printable_ascii() {
        assert_eq!(
            sanitize_reason("Transcribing talk.mp3"),
            "Transcribing talk.mp3"
        );
    }

    #[test]
    fn reason_replaces_control_and_non_ascii_characters() {
        assert_eq!(sanitize_reason("a\nb\u{0}c\u{e9}d"), "a?b?c?d");
    }

    #[test]
    fn reason_is_cut_to_the_limit_in_characters() {
        let long = "é".repeat(200);
        assert_eq!(sanitize_reason(&long).chars().count(), REASON_LIMIT);
    }

    #[test]
    fn empty_reason_gets_a_default() {
        assert_eq!(sanitize_reason("  "), "homedeck job");
        assert_eq!(sanitize_reason(""), "homedeck job");
    }

    #[test]
    fn acquire_and_release_where_supported() {
        match KeepAwake::acquire("homedeck test") {
            Ok(guard) => drop(guard),
            #[cfg(windows)]
            Err(error) => panic!("Windows always supports keeping awake: {error}"),
            #[cfg(not(windows))]
            Err(_) => {}
        }
    }

    #[test]
    fn two_guards_can_coexist() {
        if let (Ok(first), Ok(second)) = (KeepAwake::acquire("first"), KeepAwake::acquire("second"))
        {
            drop(first);
            drop(second);
        }
    }

    #[test]
    fn guards_release_in_either_order() {
        let first = KeepAwake::acquire("first");
        let second = KeepAwake::acquire("second");
        drop(second);
        drop(first);
        let third = KeepAwake::acquire("third");
        let fourth = KeepAwake::acquire("fourth");
        drop(third);
        drop(fourth);
    }

    #[test]
    fn a_guard_can_be_dropped_on_another_thread() {
        if let Ok(guard) = KeepAwake::acquire("moved") {
            std::thread::spawn(move || drop(guard)).join().unwrap();
        }
    }

    #[test]
    fn reason_at_the_limit_is_kept_whole() {
        let exact = "a".repeat(REASON_LIMIT);
        assert_eq!(sanitize_reason(&exact), exact);
        let over = "a".repeat(REASON_LIMIT + 1);
        assert_eq!(sanitize_reason(&over).len(), REASON_LIMIT);
    }

    #[test]
    fn tabs_and_delete_are_replaced_and_control_only_reasons_stay_visible() {
        assert_eq!(sanitize_reason("a\tb\u{7f}c"), "a?b?c");
        assert_eq!(sanitize_reason("\n\n"), "??");
    }

    #[test]
    fn released_while_unwinding() {
        let outcome = std::panic::catch_unwind(|| {
            let _awake = KeepAwake::acquire("panics");
            panic!("job failed");
        });
        assert!(outcome.is_err());
    }
}
