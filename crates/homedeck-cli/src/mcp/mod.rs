//! `homedeck mcp` — the third entry point, for an agent rather than a person.
//!
//! ## What it is for
//!
//! Until this existed, handing a project to an assistant was a manual gesture: a human
//! exported a bundle and passed it over. The assistant could read what it was given and
//! nothing else — so when a file was missing from the bundle it had no way to ask why,
//! and its only options were to guess or to assume the file does not exist.
//!
//! This closes that loop without a single network call. An agent already running on
//! this machine speaks JSON-RPC over a pipe and can ask the same four questions a
//! person asks at the terminal: what would an export include, is there a secret here,
//! why is this one file missing, produce the bundle.
//!
//! ## Why it is not a new crate
//!
//! It was scoped as "a thin crate over `homedeck-engine`", and reading the code changed
//! that. `preview`, `scan` and `explain` are not engine calls: they are this binary's
//! four-layer configuration resolution, the deliberate forcing of safe mode to `full`
//! for scanning, budget handling, and the report shapes other people's pipelines
//! already consume. A separate crate would have had to restate all of it, and the two
//! would have drifted — the first symptom being an agent contradicting the CLI about
//! the same project.
//!
//! So the transport lives here and calls the same builders the commands call. The whole
//! module is protocol plumbing; it decides nothing about exporting.
//!
//! ## Invariant I1 is untouched
//!
//! stdio, not HTTP. No dependency was added — `serde_json` was already here — so no
//! manifest gained a network client and the gate's `network isolation` step reads
//! exactly what it read before. A tool call runs locally and writes only where the
//! command it wraps would write.
//!
//! ## stdout is the protocol
//!
//! Nothing but JSON-RPC may ever reach stdout, which is the rule `--json` already lives
//! by, applied to a stream a machine parses continuously rather than once. Diagnostics
//! go to stderr. This is why the export tool runs quiet.

mod dispatch;
mod incoming;
mod protocol;
mod resources;
mod telegram;
mod tools;

#[cfg(test)]
use std::io::BufRead;
use std::io::Write;

use dispatch::{handle_line, pending_tool_call, run_tool_call};
use incoming::{Incoming, forward_lines};

use crate::error::Result;
use crate::exit::Outcome;

/// Serves until stdin closes.
///
/// Closing stdin is how an MCP client shuts a server down, so end-of-input is a normal
/// exit and not an error. A server that treated it as one would make every clean
/// disconnect look like a crash in the client's logs.
pub(crate) fn run() -> Result<Outcome> {
    // The reader thread is **detached**, not scoped. `serve` uses `thread::scope`, which
    // must join the reader before it can return — and the reader is blocked in
    // `read_line` until stdin closes. So a session that ended because *stdout* broke (a
    // client that stopped listening) left the process alive, holding its stdio and its
    // temporary directories, while the client believed it had gone away.
    //
    // Nothing is lost by not joining: the thread owns its own stdin handle and does
    // nothing but forward lines, so the process exiting is a complete and correct end for
    // it. `serve` keeps the scoped form because a test drives it with a finite input,
    // where the join always returns.
    //
    // A `BufReader` over `Stdin` rather than `stdin().lock()`: a `StdinLock` holds a
    // mutex guard that cannot cross a thread boundary.
    let (sender, receiver) = std::sync::mpsc::channel::<std::io::Result<String>>();
    std::thread::spawn(move || {
        forward_lines(&mut std::io::BufReader::new(std::io::stdin()), &sender);
    });

    let mut stdout = std::io::stdout();
    // A broken pipe is how a client that has stopped listening looks from here, and it
    // is a normal end of session rather than a failure to report to nobody.
    match session(&mut Incoming::new(&receiver), &mut stdout) {
        Ok(()) => Ok(Outcome::Success),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(Outcome::Success),
        Err(error) => Err(crate::error::CliError::message(format!(
            "the MCP session ended: {error}"
        ))),
    }
}

/// The read/dispatch/write loop, over any pair of streams so it can be driven by a test
/// without a process.
///
/// Test-only: the real session runs from [`run`], which detaches its reader instead of
/// scoping it. A test's input is finite, so the join always returns here.
///
/// ## Why there is a second thread
///
/// Input is read by its own thread and handed over a channel, so the loop can watch for
/// `notifications/cancelled` *while* a tool call runs. Still one request at a time:
/// anything else arriving mid-call is queued and answered in order afterwards — this
/// buys cancellation, not concurrency, since two exports would share a staging directory.
#[cfg(test)]
fn serve(input: &mut (dyn BufRead + Send), output: &mut dyn Write) -> std::io::Result<()> {
    std::thread::scope(|scope| {
        let (sender, receiver) = std::sync::mpsc::channel::<std::io::Result<String>>();
        scope.spawn(move || forward_lines(input, &sender));
        session(&mut Incoming::new(&receiver), output)
    })
}

fn session(incoming: &mut Incoming<'_>, output: &mut dyn Write) -> std::io::Result<()> {
    while let Some(line) = incoming.next_line() {
        let trimmed = line.trim().to_string();
        // Blank lines between messages are not a protocol error; ignoring them costs
        // nothing and refusing them would break a client that pads its output.
        if trimmed.is_empty() {
            continue;
        }

        let response = match pending_tool_call(&trimmed) {
            Some(call) => Some(run_tool_call(call, incoming)),
            None => handle_line(&trimmed),
        };

        if let Some(response) = response {
            output.write_all(response.to_line().as_bytes())?;
            // Flushed per message: a client is blocked waiting for this answer, and a
            // buffered response is indistinguishable from a hung server.
            output.flush()?;
        }
    }
    match incoming.error.take() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
