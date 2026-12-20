//! Running an external tool: no shell, no input, output discarded (the engine prints the
//! phrases it hears, and those are message content), killed on cancel and on timeout.

use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio_util::sync::CancellationToken;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RunEnd {
    Success,
    Failed(String),
    Cancelled,
    TimedOut,
}

pub(crate) async fn run(
    program: &Path,
    args: &[String],
    timeout: Duration,
    cancel: &CancellationToken,
) -> io::Result<RunEnd> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    tokio::select! {
        status = child.wait() => {
            let status = status?;
            if status.success() {
                Ok(RunEnd::Success)
            } else {
                Ok(RunEnd::Failed(match status.code() {
                    Some(code) => format!("exited with code {code}"),
                    None => "stopped by a signal".to_string(),
                }))
            }
        }
        () = cancel.cancelled() => {
            let _ = child.kill().await;
            Ok(RunEnd::Cancelled)
        }
        () = tokio::time::sleep(timeout) => {
            let _ = child.kill().await;
            Ok(RunEnd::TimedOut)
        }
    }
}

/// Runs a tool and returns its standard output, for `ffprobe`.
pub(crate) async fn output(
    program: &Path,
    args: &[String],
    timeout: Duration,
) -> io::Result<Vec<u8>> {
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let result = tokio::time::timeout(timeout, child)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the tool timed out"))??;
    if result.status.success() {
        Ok(result.stdout)
    } else {
        Err(io::Error::other("the tool failed"))
    }
}

#[cfg(test)]
mod tests;
