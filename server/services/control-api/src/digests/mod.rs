//! The digest workflow: the drafts the digest builder writes, and what the owner does with
//! them (spec 6.11). The text of a digest is rendered deterministically from its items, so
//! removing an item or editing the text never calls a model.

pub(crate) mod auto;
pub(crate) mod export;
pub(crate) mod markdown;
pub(crate) mod routes;
pub(crate) mod store;
