//! The assistant over the Telegram archive (stage T3): a conversation with a model that finds
//! facts only through tools, cites the messages it used and shows where it looked.
//!
//! **Offline by construction.** This crate has no HTTP client and no key store. The provider and
//! the tools arrive as the two traits of `homedeck-ai`; a front end wires the real ones
//! (`homedeck-ai-api`, `homedeck-knowledge`). That keeps invariant I1's list of crates that may
//! reach the network at three.
//!
//! What may be sent is decided by the tools (names left out, secrets masked) and recorded in the
//! sent log, where the user can read every request body that left, without the key.

pub mod agent;
pub mod citations;
mod compact;
pub mod demo;
pub mod error;
pub(crate) mod no_tools;
pub mod prompt;
pub mod settings;
pub mod store;
pub mod validate;

pub use agent::{Answer, Environment, Event, Question, ToolStep, answer, replay_step};
pub use citations::Citation;
pub use demo::{DEMO_MODEL, DemoProvider};
pub use error::{AssistantError, Result};
pub use settings::AssistantSettings;
pub use store::{ConversationInfo, ConversationStore, StoredTurn, TurnRole, TurnStatus};
