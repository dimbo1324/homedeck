//! The spending guard's doors in the control API (Q73 item 9): today's use against the limits
//! (`GET /v1/spending`, the morning report), the week's lines for the weekly report, and the
//! watch that tells the owner through the bot.
//!
//! The counting and the refusing are in `server_common::spending`, done by every service that
//! calls a model; this service only reads the same ledger and speaks, so there is one place
//! that raises alerts and "at most once per day" is kept in one memory.

pub(crate) mod decision;
mod read;
pub(crate) mod watch;
mod week;

pub(crate) use read::report;
pub(crate) use week::lines as week_lines;

#[cfg(test)]
mod tests;
