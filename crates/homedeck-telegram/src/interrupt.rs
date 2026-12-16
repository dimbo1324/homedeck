//! Ctrl-C, Ctrl-Break and closing the console, for a collector run from a terminal.
//!
//! Without a handler the first Ctrl-C ends the process at once: the parts on disk survive
//! (every write is atomic and recovery takes care of the rest), but the live buffer of edits
//! and deletions is lost. The front end that runs the collector in a console asks for these
//! signals here because the listener needs the async runtime this crate already carries.

use crossbeam_channel::{Receiver, TrySendError, bounded};

use crate::error::{Result, TelegramError};

/// How many requests may wait unread; one is enough to stop, the rest are repeats.
const QUEUE: usize = 4;

/// A channel that receives one message per interrupt. The first asks for a graceful stop;
/// the caller decides what a second one means. The handlers are in place when this returns.
pub fn console_interrupts() -> Result<Receiver<()>> {
    let (sender, receiver) = bounded(QUEUE);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| TelegramError::Thread)?;
    let mut listener = {
        let _entered = runtime.enter();
        Listener::new().map_err(|_| TelegramError::Thread)?
    };
    std::thread::Builder::new()
        .name("console-interrupts".to_string())
        .spawn(move || {
            runtime.block_on(async move {
                while listener.next().await {
                    if let Err(TrySendError::Disconnected(())) = sender.try_send(()) {
                        break;
                    }
                }
            });
        })
        .map_err(|_| TelegramError::Thread)?;
    Ok(receiver)
}

#[cfg(unix)]
struct Listener {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Listener {
    fn new() -> std::io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
            hangup: signal(SignalKind::hangup())?,
        })
    }

    async fn next(&mut self) -> bool {
        tokio::select! {
            received = self.interrupt.recv() => received.is_some(),
            received = self.terminate.recv() => received.is_some(),
            received = self.hangup.recv() => received.is_some(),
        }
    }
}

#[cfg(windows)]
struct Listener {
    interrupt: tokio::signal::windows::CtrlC,
    brk: tokio::signal::windows::CtrlBreak,
    close: tokio::signal::windows::CtrlClose,
}

#[cfg(windows)]
impl Listener {
    fn new() -> std::io::Result<Self> {
        use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
        Ok(Self {
            interrupt: ctrl_c()?,
            brk: ctrl_break()?,
            close: ctrl_close()?,
        })
    }

    async fn next(&mut self) -> bool {
        tokio::select! {
            received = self.interrupt.recv() => received.is_some(),
            received = self.brk.recv() => received.is_some(),
            received = self.close.recv() => received.is_some(),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn an_interrupt_reaches_the_channel_and_the_process_survives() {
        let interrupts = console_interrupts().expect("listener");
        signal_hook::low_level::raise(signal_hook::consts::SIGINT).expect("raise");
        interrupts
            .recv_timeout(Duration::from_secs(10))
            .expect("the interrupt was not delivered");
    }
}
