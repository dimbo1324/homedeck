//! The collected Telegram archive. The control API mounts it read-only on purpose, so it
//! can measure it but only the collector can delete there: the wipe is a command to it.

use std::path::PathBuf;
use std::time::Duration;

use homedeck_chats::layout::iter_chat_folders;
use server_common::CommonError;
use server_common::ctl::{CollectorReply, CollectorRequest, commands};
use server_common::subjects;
use server_common::tree::tree_stats;

use super::error::{CleanupError, Reason, StepFailure};
use super::files::Counts;
use crate::state::AppState;

/// Deleting a large archive takes a while, and the facade is stopped and started around it.
pub(crate) const WIPE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Chat folders and bytes of the archive in every online part; a part that is not attached
/// is not counted (the plan names it as staying).
pub(crate) async fn measure(state: &AppState) -> Result<Counts, CleanupError> {
    let storage = crate::storage::load(state)
        .await
        .map_err(|error| match error {
            crate::storage::StorageApiError::Registry(inner) => CleanupError::Registry(inner),
            other => CleanupError::Task(other.to_string()),
        })?;
    let roots: Vec<PathBuf> = storage
        .online_dirs(server_common::storage::Kind::Archive)
        .into_iter()
        .map(|(_, dir)| dir)
        .collect();
    tokio::task::spawn_blocking(move || {
        let mut counts = Counts::default();
        for root in roots {
            let folders = iter_chat_folders(&root)
                .map_err(|_| std::io::Error::other("the archive could not be listed"))?;
            for folder in folders {
                counts.items += 1;
                counts.bytes = counts.bytes.saturating_add(tree_stats(&folder)?.bytes);
            }
        }
        Ok::<_, std::io::Error>(counts)
    })
    .await?
    .map_err(CleanupError::from)
}

pub(crate) async fn wipe(state: &AppState, actor: &str) -> Result<Counts, StepFailure> {
    let request = CollectorRequest {
        actor: actor.to_string(),
        ..CollectorRequest::default()
    };
    let subject = subjects::ctl_collector(commands::WIPE_ARCHIVE);
    let reply = state
        .bus
        .request::<CollectorRequest, CollectorReply>(&subject, &request, WIPE_TIMEOUT)
        .await;
    match reply {
        Ok(CollectorReply::Wiped { chats, bytes, .. }) => Ok(Counts {
            items: u64::try_from(chats).unwrap_or(u64::MAX),
            bytes,
        }),
        Ok(CollectorReply::Error { code, .. }) => Err(refusal(&code)),
        Ok(_) => Err(StepFailure::new(
            Reason::CollectorRefused,
            "an unexpected reply",
        )),
        Err(CommonError::Request { reason, .. }) if reason.starts_with("no reply within") => {
            Err(StepFailure::new(Reason::Timeout, reason))
        }
        Err(CommonError::Request { reason, .. }) => {
            Err(StepFailure::new(Reason::CollectorUnavailable, reason))
        }
        Err(error) => Err(StepFailure::new(Reason::Bus, error)),
    }
}

fn refusal(code: &str) -> StepFailure {
    let reason = if code == "busy" {
        Reason::CollectorBusy
    } else if code == "not_running" || code == "not_configured" {
        Reason::CollectorUnavailable
    } else {
        Reason::CollectorRefused
    };
    StepFailure::new(reason, code)
}

#[cfg(test)]
mod tests;
