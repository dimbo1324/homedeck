//! Finding things in the Telegram archive (Q69): a search index derived from the parts, one
//! query language for the window, the command line and a model, and periods such as "last
//! week" turned into exact bounds by code. No network, no model.
//!
//! The index is a cache. Deleting it loses nothing: the next pass builds it again.

pub mod error;
pub mod index;
pub mod period;
pub mod query;

pub use error::{KnowledgeError, Result};
