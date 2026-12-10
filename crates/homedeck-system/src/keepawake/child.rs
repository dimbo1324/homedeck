//! The Unix way: a helper process that holds the inhibition for as long as it lives.
//! `caffeinate` on macOS, `systemd-inhibit` on Linux. No shell is involved.

use std::io;
use std::process::{Child, Command, Stdio};

use crate::model::SystemError;

#[cfg(target_os = "linux")]
const SETTLE: std::time::Duration = std::time::Duration::from_millis(100);

#[derive(Debug)]
pub(super) struct Guard {
    child: Child,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(target_os = "macos")]
const TOOL: &str = "/usr/bin/caffeinate";
#[cfg(target_os = "linux")]
const TOOL: &str = "systemd-inhibit";

fn command(reason: &str) -> Command {
    #[cfg(target_os = "macos")]
    {
        let _ = reason;
        let mut command = Command::new(TOOL);
        command
            .arg("-i")
            .arg("-w")
            .arg(std::process::id().to_string());
        command
    }
    #[cfg(target_os = "linux")]
    {
        let mut command = Command::new(TOOL);
        command
            .arg("--what=sleep:idle")
            .arg("--who=homedeck")
            .arg(format!("--why={}", super::sanitize_reason(reason)))
            .arg("--mode=block")
            // Holds the lock for as long as homedeck lives, even if it is killed before
            // the guard drops: `tail --pid` exits with this process, and the inhibitor
            // with it.
            .arg("tail")
            .arg(format!("--pid={}", std::process::id()))
            .arg("-f")
            .arg("/dev/null");
        command
    }
}

fn unavailable(reason: String) -> SystemError {
    SystemError::Unavailable {
        what: "sleep inhibition",
        reason,
    }
}

pub(super) fn acquire(reason: &str) -> Result<Guard, SystemError> {
    let child = command(reason)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| match source.kind() {
            io::ErrorKind::NotFound => unavailable(format!("{TOOL} was not found")),
            _ => SystemError::Os {
                call: "spawn sleep inhibitor",
                source,
            },
        })?;
    #[cfg(target_os = "linux")]
    let mut child = child;
    #[cfg(target_os = "linux")]
    {
        std::thread::sleep(SETTLE);
        match child.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => return Err(unavailable(format!("{TOOL} exited with {status}"))),
            Err(source) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(SystemError::Os {
                    call: "wait for sleep inhibitor",
                    source,
                });
            }
        }
    }
    Ok(Guard { child })
}
