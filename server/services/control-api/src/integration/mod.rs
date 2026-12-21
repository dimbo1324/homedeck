//! Integration tests: a real Postgres (pgvector) and a real NATS with JetStream in containers,
//! the real router, and a scripted stand-in for the collector. They live inside the crate
//! rather than under `tests/` because a binary crate offers nothing to an external test.
//!
//! Every test is `#[ignore = "needs Docker"]`; the gate runs them with `--include-ignored`.

mod api_security;
mod background;
mod backup;
mod chats;
mod cleanup;
mod digests;
mod harness;
mod ops;
mod reports;
mod secrets;
mod selfcheck;
mod spending;
mod startup;

#[allow(unused_imports)]
pub(crate) use harness::{Collector, Harness};
