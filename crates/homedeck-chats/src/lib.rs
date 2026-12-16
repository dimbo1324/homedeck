//! The Telegram archive on disk (Q69): ChatImport's folder format, read and written byte
//! for byte. No network and no Telegram here; the collector, the search index, knowledge
//! packs and the CLI all stand on this crate.
//!
//! Three rules hold everywhere:
//!
//! - The JSONL parts are the only truth about messages; `state.json` is a cache of them.
//! - A line that was read is never serialised again. Rewriting a month carries the original
//!   bytes, because a re-serialised line could lose fields this version does not know.
//! - Functions that stamp a time take it as an argument. Nothing here reads the clock.

pub mod archive_settings;
pub mod demo;
pub mod error;
pub mod export;
pub mod fileio;
pub mod integrity;
pub mod layout;
pub mod library;
pub mod lock;
pub mod media_files;
pub mod month_commit;
pub mod reader;
pub mod record;
pub mod recover;
pub mod refs;
pub mod root;
pub mod selector;
pub mod state;
pub mod store;
pub mod textnorm;
pub mod time;
pub mod trim;
pub mod writer;

pub use error::{ChatsError, Result};
pub use record::{DeleteRecord, EditRecord, MediaInfo, MediaSavedRecord, MessageRecord, Record};
pub use state::{BackfillState, ChatState, ChunkInfo, Phase};
pub use time::UtcSeconds;
