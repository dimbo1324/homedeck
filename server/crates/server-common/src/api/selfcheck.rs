//! `POST /v1/selfcheck/purge` (Q73 item 7): `hdctl check` removes the invented chat it wrote
//! from the index. The chat is `selfcheck::CHAT_ID`, a constant of the server; the body is
//! `Confirm` and carries no id. Table names are fixed words, never data.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfcheckPurged {
    pub table: String,
    pub rows: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfcheckPurge {
    /// Only the tables that held something of the chat.
    pub removed: Vec<SelfcheckPurged>,
    pub total: u64,
}
