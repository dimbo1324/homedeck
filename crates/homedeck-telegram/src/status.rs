//! The snapshots the facade returns. Plain data: ids, counters and short words.

use homedeck_chats::UtcSeconds;
use homedeck_chats::state::ChatState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    NotConfigured,
    NeedLogin,
    Starting,
    Running,
    Paused,
    Stopping,
    Stopped,
    Error,
}

impl RunState {
    /// The word the windows show; a contract with the web view.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::NeedLogin => "need_login",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackfillKind {
    Running,
    Waiting,
    Paused,
    DiskStopped,
    Retrying,
    Done,
    NoAccess,
    Idle,
}

impl BackfillKind {
    /// The word the windows show; a contract with the web view.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Paused => "paused",
            Self::DiskStopped => "disk_stopped",
            Self::Retrying => "retrying",
            Self::Done => "done",
            Self::NoAccess => "no_access",
            Self::Idle => "idle",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackfillView {
    pub kind: BackfillKind,
    /// Message ids are not dense, so this is only approximate.
    pub progress: Option<f64>,
    pub month: Option<String>,
    pub retry_at: Option<UtcSeconds>,
    pub detail: Option<String>,
}

impl Default for BackfillView {
    fn default() -> Self {
        Self {
            kind: BackfillKind::Idle,
            progress: None,
            month: None,
            retry_at: None,
            detail: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatStatus {
    pub chat_id: i64,
    pub title: String,
    pub phase: String,
    pub last_id: i64,
    pub records: u64,
    pub newest_date: Option<UtcSeconds>,
    pub oldest_date: Option<UtcSeconds>,
    pub paused: bool,
    pub error: Option<String>,
    pub last_contact_at: Option<UtcSeconds>,
    pub last_recheck_at: Option<UtcSeconds>,
    pub backfill: BackfillView,
    /// Edits and deletions may be missing from here on: a full buffer lost track of some.
    pub possible_loss_since: Option<UtcSeconds>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiskView {
    pub free_bytes: u64,
    pub low_bytes: u64,
    pub high_bytes: u64,
}

/// What the last lookup of a library entry gave, for the Library slide.
pub const LOOKUP_FAILED: &str = "lookup_failed";

/// One library entry's lookup. `reference` is shown the way [`display_ref`] shows it, so an
/// invite hash never leaves the crate; `status` is a [`ResolveStatus`] word or
/// [`LOOKUP_FAILED`].
///
/// [`display_ref`]: homedeck_chats::refs::display_ref
/// [`ResolveStatus`]: crate::ResolveStatus
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryResolution {
    pub reference: String,
    pub status: &'static str,
    pub chat_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServiceStatus {
    pub state: RunState,
    pub chats: Vec<ChatStatus>,
    pub disk: Option<DiskView>,
    pub flood_waits: Vec<(i64, u32)>,
    pub warnings: Vec<String>,
    pub library: Vec<LibraryResolution>,
    /// Every enabled entry was looked up at least once since the collector started.
    pub library_synced: bool,
}

impl ServiceStatus {
    pub fn empty(state: RunState) -> Self {
        Self {
            state,
            chats: Vec::new(),
            disk: None,
            flood_waits: Vec::new(),
            warnings: Vec::new(),
            library: Vec::new(),
            library_synced: false,
        }
    }
}

pub(crate) fn backfill_progress(state: &ChatState) -> Option<f64> {
    let head = state.backfill.head_id;
    let span = head - state.floor_id;
    if state.backfill.done {
        return Some(1.0);
    }
    if head == 0 || span <= 0 || state.backfill.oldest_done_id == 0 {
        return None;
    }
    let walked = (head - state.backfill.oldest_done_id) as f64;
    Some((walked / span as f64).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::{BackfillKind, RunState};

    #[test]
    fn the_words_of_a_run_state_and_a_backfill_kind_are_a_contract() {
        let states = [
            RunState::NotConfigured,
            RunState::NeedLogin,
            RunState::Starting,
            RunState::Running,
            RunState::Paused,
            RunState::Stopping,
            RunState::Stopped,
            RunState::Error,
        ]
        .map(RunState::as_str);
        assert_eq!(
            states,
            [
                "not_configured",
                "need_login",
                "starting",
                "running",
                "paused",
                "stopping",
                "stopped",
                "error"
            ]
        );
        let kinds = [
            BackfillKind::Running,
            BackfillKind::Waiting,
            BackfillKind::Paused,
            BackfillKind::DiskStopped,
            BackfillKind::Retrying,
            BackfillKind::Done,
            BackfillKind::NoAccess,
            BackfillKind::Idle,
        ]
        .map(BackfillKind::as_str);
        assert_eq!(
            kinds,
            [
                "running",
                "waiting",
                "paused",
                "disk_stopped",
                "retrying",
                "done",
                "no_access",
                "idle"
            ]
        );
    }
}
