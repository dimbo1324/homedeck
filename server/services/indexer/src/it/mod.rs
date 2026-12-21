//! Integration tests over real Postgres (pgvector) and NATS (JetStream) in containers.
//!
//! They live inside the crate, not under `tests/`, because the indexer is a binary: its
//! engine and handlers are not importable from outside. All are `#[ignore = "needs Docker"]`;
//! the gate runs them with `--include-ignored` where Docker exists.

mod enrichment;
mod harness;
mod indexing;
mod jobs_and_reconcile;
mod parts;
