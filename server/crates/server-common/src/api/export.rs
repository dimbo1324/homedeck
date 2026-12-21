//! `POST /v1/export/markdown` (Q73 item 16): the Markdown copy for Obsidian. Counts only.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MarkdownExportResult {
    pub written: u32,
    pub unchanged: u32,
    pub failed: u32,
}
