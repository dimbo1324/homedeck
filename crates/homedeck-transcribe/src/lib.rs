//! Local transcription of recordings: the owner's standalone tool brought into homedeck as
//! a module (owner decision 2026-12-10, Q68).
//!
//! The CrispASR engine does the recognition; ffmpeg and ffprobe extract the audio; a
//! Chromium-based browser already on the machine prints the PDF. This crate finds them,
//! chooses a model from the three-layer catalog, runs one to ten recordings at a time,
//! reports every stage, and writes Markdown, text, PDF and JSON per recording.
//!
//! No network (invariant I1): updates of the engine, the models and the catalog live in
//! `homedeck-transcribe-updates`. The engine is given explicit local paths only, never an
//! option that lets it download a model itself. Sources are only read (I2); links are not
//! followed (I7).

pub mod catalog;
mod choice;
mod compare;
mod context;
mod discover;
mod documents;
mod engine;
mod error;
pub mod layout;
mod media;
mod model;
mod monitor;
mod names;
mod overall;
mod pdf;
mod plan;
mod process;
mod runner;
pub mod settings;
mod status;
#[cfg(test)]
mod testing;
mod tools;

pub use compare::compare;
pub use discover::discover;
pub use engine::{EngineInfo, ResolvedEngine, engine_info, find_engine};
pub use error::{Result, TranscribeError, code, warning};
pub use layout::{ToolsLayout, resolve_tools_dir, resolve_tools_dir_from_env, write_atomically};
pub use model::*;
pub use monitor::ResourceMonitor;
pub use plan::plan;
pub use runner::run;
pub use status::status;

/// The longest console line a [`TranscribeEvent::Log`] carries.
pub const MAX_LOG_MESSAGE_CHARS: usize = 400;
