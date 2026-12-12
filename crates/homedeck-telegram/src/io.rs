use crate::halt::{Halt, HaltResult};

/// Heavy file work (a month rewrite, a recovery, a trim) runs on the blocking pool so the
/// collector's one thread keeps serving Telegram. Tests run it inline: the blocking pool
/// would let a paused clock jump forward while a file is being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IoMode {
    Pool,
    #[cfg(test)]
    Inline,
}

pub(crate) async fn run_blocking<T, F>(mode: IoMode, work: F) -> HaltResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    match mode {
        IoMode::Pool => tokio::task::spawn_blocking(work)
            .await
            .map_err(|_| Halt::Lost("blocking_task")),
        #[cfg(test)]
        IoMode::Inline => Ok(work()),
    }
}
