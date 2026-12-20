//! Every statement the indexer runs against Postgres, grouped by table. Runtime queries
//! only; a statement that writes many rows is one multi-row `INSERT` or an `UNNEST` join,
//! never one round trip per row.

pub(crate) mod aux_text;
pub(crate) mod links;
pub(crate) mod media;
pub(crate) mod messages;
pub(crate) mod progress;
pub(crate) mod prune;
