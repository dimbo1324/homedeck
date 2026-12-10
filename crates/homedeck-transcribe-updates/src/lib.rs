//! Updates of the transcription engine, its models and the model catalog — the second
//! crate permitted to reach the network (invariant I1, owner decision 2026-12-10, Q68).
//!
//! Nothing here runs unless a person presses a button: no check at start-up or on opening
//! the module. Requests go over HTTPS to an allowlist of hosts, every redirect checked
//! against it; every downloaded file is verified by SHA-256 before it is used; a new
//! engine is smoke-tested before it is switched to, and the version it replaces is kept
//! for a rollback. Only the two front ends may depend on this crate.

mod error;
mod model;

pub use error::{UpdateError, code};
pub use model::*;
