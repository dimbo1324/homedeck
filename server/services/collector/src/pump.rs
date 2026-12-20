//! The bridge from the facade's blocking channel to the async side. One blocking task per
//! start of the facade drains the crossbeam receiver and forwards each event.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use homedeck_telegram::ServiceEvent;
use server_common::shutdown::GRACE;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

const POLL: Duration = Duration::from_millis(500);
const SLACK: Duration = Duration::from_secs(2);

/// Runs until the facade drops its sender (it has stopped) or, after `cancel`, until
/// [`GRACE`] plus a little has passed: a facade that cannot stop must not hold the process.
pub(crate) fn spawn(
    events: Receiver<ServiceEvent>,
    out: UnboundedSender<ServiceEvent>,
    cancel: CancellationToken,
) -> JoinHandle<()> {
    tokio::task::spawn_blocking(move || {
        let mut deadline: Option<Instant> = None;
        loop {
            match events.recv_timeout(POLL) {
                Ok(event) => {
                    if out.send(event).is_err() {
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if cancel.is_cancelled() {
                let limit = *deadline.get_or_insert_with(|| Instant::now() + GRACE + SLACK);
                if Instant::now() >= limit {
                    return;
                }
            }
        }
    })
}

#[cfg(test)]
mod tests;
