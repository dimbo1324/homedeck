//! The pure logic of finding things in the archive. No I/O, no database, no network: every
//! function here is deterministic, which is what lets the indexer, analytics and the agent
//! agree on a hash, a term or a period.

pub mod hot;
pub mod lang;
pub mod period;
pub mod query;
pub mod simhash;
pub mod terms;
pub mod text;
pub mod urls;
