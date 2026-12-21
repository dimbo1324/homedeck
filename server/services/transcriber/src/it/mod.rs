//! Integration tests: Postgres (pgvector) and NATS (JetStream) in containers, and shell
//! scripts standing in for CrispASR, ffmpeg and ffprobe, so the whole job path runs without a
//! GPU. Unix only (the fakes are `sh` scripts) and `#[ignore = "needs Docker"]`.

#![cfg(unix)]

mod harness;
mod jobs;
mod night_queue;
mod store_it;
mod waiting;
