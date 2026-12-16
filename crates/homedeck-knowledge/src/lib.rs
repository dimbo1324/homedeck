//! Finding things in the Telegram archive (Q69): a search index derived from the parts, one
//! query language for the window, the command line and a model, and periods such as "last
//! week" turned into exact bounds by code. No network, no model.
//!
//! [`tools`] is what a model may call over the archive: the same reads, with names left out and
//! secrets masked.
//!
//! The index is a cache. Deleting it loses nothing: the next pass builds it again.

pub mod dupes;
pub mod error;
mod hash;
mod ids;
pub mod index;
pub mod packs;
pub mod period;
pub mod query;
mod sqlite;
pub mod stats;
pub mod threads;
pub mod tools;
pub mod topics;
pub mod userdata;

pub use error::{KnowledgeError, Result};
