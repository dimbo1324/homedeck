//! Ctrl-C and `SIGTERM` for a command that runs other programs.
//!
//! `homedeck transcribe` starts the speech engine and its helpers in a process group of
//! their own, so a cancel can end all of them together; the terminal's Ctrl-C therefore
//! reaches only homedeck. Without a handler homedeck would die at once and leave the
//! engine running and its work folder behind. With this one, the first signal cancels the
//! token: the run ends its engines, removes its work folder and returns as cancelled. A
//! second signal means the person will not wait: the process ends there.
//!
//! On Windows the engine shares the console and receives Ctrl-C itself, so nothing is
//! installed there.

use homedeck_core::CancellationToken;

#[cfg(unix)]
const REPEATED_SIGNAL_EXIT_CODE: i32 = 130;

/// A token that the first Ctrl-C or `SIGTERM` cancels. If the handler cannot be installed
/// the token still works; the signals keep their default effect.
pub(crate) fn cancelled_by_signals() -> CancellationToken {
    let token = CancellationToken::new();
    #[cfg(unix)]
    {
        let cancel = token.clone();
        let mut first = true;
        let _installed = listen(move || {
            if std::mem::take(&mut first) {
                crate::output::note("stopping… (press Ctrl-C again to quit at once)");
                cancel.cancel();
            } else {
                std::process::exit(REPEATED_SIGNAL_EXIT_CODE);
            }
        });
    }
    token
}

#[cfg(unix)]
fn listen(mut on_signal: impl FnMut() + Send + 'static) -> std::io::Result<()> {
    use signal_hook::consts::{SIGINT, SIGTERM};
    use signal_hook::iterator::Signals;

    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    std::thread::Builder::new()
        .name("cancel-signals".to_string())
        .spawn(move || {
            for _signal in signals.forever() {
                on_signal();
            }
        })?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::{Duration, Instant};

    use signal_hook::consts::SIGTERM;
    use signal_hook::low_level::raise;

    use super::*;

    #[test]
    fn the_first_signal_cancels_the_token_and_the_process_survives() {
        let token = cancelled_by_signals();
        assert!(!token.is_cancelled());
        raise(SIGTERM).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while !token.is_cancelled() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(token.is_cancelled());
    }
}
