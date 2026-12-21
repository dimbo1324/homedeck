//! The agent's tools over Postgres (spec §6.7, §6.10): hybrid search and the readers around it.
//!
//! One implementation serves three doors: the agent's loop, the MCP server and the HTTP API
//! (`/v1/tools/{name}`). Every tool is read-only except `draft_digest`, which asks for a draft
//! and never publishes. Every answer is data: it is cut to the limits of [`budget`], its text
//! passes the privacy filter of [`privacy`], and the messages it names are reported as
//! [`SourceInfo`] so a caller can tell which citations a tool really returned.

mod args;
mod budget;
pub mod context;
pub mod embed;
pub mod error;
mod observed;
mod pg_query;
pub mod privacy;
mod registry;
mod render;
pub mod scope;
mod search;
pub mod sources;
mod tools;

pub use context::{Access, SourceInfo, ToolContext, ToolEnv, marker};
pub use error::{Result, ToolError};
pub use registry::{DATA_NOTICE, Tool, ToolOutcome, ToolRegistry, ToolSpec};
pub use tools::default_registry;
