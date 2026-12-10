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
        #[cfg(target_os = "linux")]
        kill_group(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The inhibitor leads its own process group, so the group's id is its pid and one
/// signal reaches the `tail` it started as well.
#[cfg(target_os = "linux")]
fn kill_group(pid: u32) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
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
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn processes_in_group(group: u32) -> usize {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return 0;
        };
        entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .bytes()
                    .all(|b| b.is_ascii_digit())
            })
            .filter_map(|entry| std::fs::read_to_string(entry.path().join("stat")).ok())
            .filter(|stat| {
                let Some((_, rest)) = stat.rsplit_once(')') else {
                    return false;
                };
                let mut fields = rest.split_whitespace();
                let state = fields.next();
                let group_field = fields.nth(1);
                state != Some("Z") && group_field == Some(group.to_string().as_str())
            })
            .count()
    }

    #[test]
    fn dropping_the_guard_ends_the_inhibitor_and_its_tail() {
        let Ok(guard) = acquire("homedeck test") else {
            return;
        };
        let group = guard.child.id();
        assert!(
            processes_in_group(group) >= 1,
            "the inhibitor group is alive while the guard is held"
        );
        drop(guard);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while processes_in_group(group) > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(processes_in_group(group), 0);
    }
}
