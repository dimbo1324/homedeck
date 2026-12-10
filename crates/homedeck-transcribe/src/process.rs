use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use homedeck_core::CancellationToken;

const POLL: Duration = Duration::from_millis(100);
const DRAIN_GRACE: Duration = Duration::from_millis(400);
const READ_CHUNK: usize = 8192;

#[derive(Debug, Clone)]
pub(crate) struct CommandSpec {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) timeout: Option<Duration>,
}

impl CommandSpec {
    pub(crate) fn new(program: impl Into<PathBuf>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            timeout: None,
        }
    }

    pub(crate) fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub(crate) fn display(&self) -> String {
        std::iter::once(self.program.display().to_string())
            .chain(self.args.iter().cloned())
            .map(|part| {
                if part.is_empty() || part.contains(char::is_whitespace) {
                    format!("\"{part}\"")
                } else {
                    part
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) code: Option<i32>,
    pub(crate) cancelled: bool,
    pub(crate) timed_out: bool,
}

impl Outcome {
    pub(crate) fn succeeded(&self) -> bool {
        self.code == Some(0) && !self.cancelled && !self.timed_out
    }
}

/// The one place a child process is started, so a test can script every program the
/// module runs without any of them being installed.
pub(crate) trait Launcher: Sync {
    /// Runs the command to its end, handing every line of its combined output to
    /// `on_line` and its pid to `on_start`. A cancelled token kills the child.
    fn run(
        &self,
        spec: &CommandSpec,
        cancel: &CancellationToken,
        on_start: &mut dyn FnMut(u32),
        on_line: &mut dyn FnMut(&str),
    ) -> std::io::Result<Outcome>;
}

pub(crate) struct SystemLauncher;

impl Launcher for SystemLauncher {
    fn run(
        &self,
        spec: &CommandSpec,
        cancel: &CancellationToken,
        on_start: &mut dyn FnMut(u32),
        on_line: &mut dyn FnMut(&str),
    ) -> std::io::Result<Outcome> {
        let mut command = Command::new(&spec.program);
        command
            .args(&spec.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        own_group_without_window(&mut command);
        let mut child = command.spawn()?;
        on_start(child.id());

        let (sender, receiver) = mpsc::channel::<String>();
        if let Some(stream) = child.stdout.take() {
            spawn_reader(stream, sender.clone());
        }
        if let Some(stream) = child.stderr.take() {
            spawn_reader(stream, sender.clone());
        }
        drop(sender);

        let started = Instant::now();
        let mut outcome = Outcome::default();
        let mut open = true;
        let status = loop {
            if open {
                match receiver.recv_timeout(POLL) {
                    Ok(line) => on_line(&line),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => open = false,
                }
            } else {
                std::thread::sleep(Duration::from_millis(25));
            }
            if cancel.is_cancelled() {
                outcome.cancelled = true;
                break stop(&mut child);
            }
            if spec.timeout.is_some_and(|limit| started.elapsed() > limit) {
                outcome.timed_out = true;
                break stop(&mut child);
            }
            if let Some(status) = child.try_wait()? {
                break Ok(status);
            }
        };
        while let Ok(line) = receiver.recv_timeout(DRAIN_GRACE) {
            on_line(&line);
        }
        outcome.code = status?.code();
        Ok(outcome)
    }
}

/// Ends the child and whatever it started: a browser's launcher hands printing to helper
/// processes that would otherwise outlive a cancel and hold the work folder.
fn stop(child: &mut std::process::Child) -> std::io::Result<std::process::ExitStatus> {
    kill_tree(child.id());
    let _ = child.kill();
    child.wait()
}

#[cfg(windows)]
fn kill_tree(pid: u32) {
    let mut command = Command::new("taskkill");
    command
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    own_group_without_window(&mut command);
    let _ = command.status();
}

/// The child leads its own process group (see [`own_group_without_window`]), so the
/// group's id is its pid.
#[cfg(unix)]
fn kill_tree(pid: u32) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(not(any(windows, unix)))]
fn kill_tree(_pid: u32) {}

fn spawn_reader(mut stream: impl Read + Send + 'static, sender: mpsc::Sender<String>) {
    std::thread::spawn(move || {
        let mut splitter = LineSplitter::default();
        let mut chunk = [0u8; READ_CHUNK];
        let mut lines = Vec::new();
        loop {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    splitter.push(&chunk[..read], &mut lines);
                    for line in lines.drain(..) {
                        if sender.send(line).is_err() {
                            return;
                        }
                    }
                }
            }
        }
        if let Some(line) = splitter.finish() {
            let _ = sender.send(line);
        }
    });
}

/// No console window on Windows; on Unix a process group of its own, so a cancel can end
/// the child's helpers with it.
fn own_group_without_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(any(windows, unix)))]
    let _ = command;
}

/// A line longer than this is passed on in pieces, so output that never breaks a line
/// cannot grow without bound.
const MAX_LINE_BYTES: usize = 64 * 1024;

/// Splits a byte stream into lines on `\n` and on `\r`, so a progress line that rewrites
/// itself arrives as it is printed. Empty lines are dropped.
#[derive(Default)]
pub(crate) struct LineSplitter {
    pending: Vec<u8>,
}

impl LineSplitter {
    pub(crate) fn push(&mut self, bytes: &[u8], out: &mut Vec<String>) {
        for &byte in bytes {
            if byte == b'\n' || byte == b'\r' {
                if let Some(line) = self.take() {
                    out.push(line);
                }
            } else {
                self.pending.push(byte);
                if self.pending.len() >= MAX_LINE_BYTES
                    && let Some(line) = self.take()
                {
                    out.push(line);
                }
            }
        }
    }

    pub(crate) fn finish(&mut self) -> Option<String> {
        self.take()
    }

    fn take(&mut self) -> Option<String> {
        if self.pending.is_empty() {
            return None;
        }
        let line = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_split_on_newlines_and_carriage_returns() {
        let mut splitter = LineSplitter::default();
        let mut out = Vec::new();
        splitter.push(b"one\r\ntwo\rthr", &mut out);
        splitter.push(b"ee\n\nfour", &mut out);
        assert_eq!(out, ["one", "two", "three"]);
        assert_eq!(splitter.finish().as_deref(), Some("four"));
        assert_eq!(splitter.finish(), None);
    }

    #[test]
    fn output_that_never_ends_a_line_is_passed_on_in_bounded_pieces() {
        let mut splitter = LineSplitter::default();
        let mut out = Vec::new();
        let chunk = vec![b'x'; 10_000];
        for _ in 0..20 {
            splitter.push(&chunk, &mut out);
        }
        assert_eq!(out.len(), 3);
        assert!(out.iter().all(|line| line.len() == MAX_LINE_BYTES));
        assert!(splitter.pending.len() < MAX_LINE_BYTES);
        assert_eq!(
            splitter.finish().map(|rest| rest.len()),
            Some(200_000 - 3 * MAX_LINE_BYTES)
        );
    }

    #[test]
    fn invalid_utf8_is_replaced_not_dropped() {
        let mut splitter = LineSplitter::default();
        let mut out = Vec::new();
        splitter.push(b"a\xffb\n", &mut out);
        assert_eq!(out, ["a\u{fffd}b"]);
    }

    #[test]
    fn display_quotes_only_what_needs_it() {
        let spec = CommandSpec::new("tool", vec!["-f".into(), "a b".into(), "".into()]);
        assert_eq!(spec.display(), "tool -f \"a b\" \"\"");
    }

    #[test]
    fn outcome_succeeds_only_on_a_clean_zero() {
        let clean = Outcome {
            code: Some(0),
            ..Outcome::default()
        };
        assert!(clean.succeeded());
        assert!(
            !Outcome {
                cancelled: true,
                ..clean
            }
            .succeeded()
        );
        assert!(!Outcome::default().succeeded());
    }
}
