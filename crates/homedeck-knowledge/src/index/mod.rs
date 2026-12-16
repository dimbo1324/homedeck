//! The search index: one SQLite file per archive, one writer, any number of readers.

mod cursor;
mod discussions;
mod indexer;
mod reader;
mod schema;
mod sources;
mod topic_hits;
mod writer;

use std::path::{Path, PathBuf};

pub use discussions::{Thread, TopicInfo};
pub use indexer::{IndexBuilder, Progress};
pub use reader::{
    ChatChoice, Context, ContextMessage, IndexReader, IndexStatus, MAX_CONTEXT, MAX_LIMIT,
    SHORT_SCAN_ROWS, SearchHit, SearchOptions, SearchPage, SearchRequest, Sort, TOTAL_CAP,
    chat_matches,
};
pub(crate) use reader::{Plan, Source, source};
pub use schema::{SCHEMA_VERSION, check_trigram};
pub use sources::{IndexSource, LIVE_SOURCE, SearchSources, SourceListing};
pub use topic_hits::TopicRefresh;
pub use writer::IndexWriter;

pub const BATCH_RECORDS: usize = 2000;

/// `<data_dir>/knowledge/index/live.sqlite`, the index of the archive in the settings.
pub fn live_index_path(data_dir: &Path) -> PathBuf {
    index_dir(data_dir).join("live.sqlite")
}

/// An index of its own for an archive opened by path, so that looking into another folder
/// does not throw the live index away.
pub fn index_path_for(data_dir: &Path, root: &Path) -> PathBuf {
    let mark = crc32fast::hash(root.to_string_lossy().as_bytes());
    index_dir(data_dir).join(format!("folder-{mark:08x}.sqlite"))
}

fn index_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("knowledge").join("index")
}
