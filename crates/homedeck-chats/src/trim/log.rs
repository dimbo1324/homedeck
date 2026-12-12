//! `_trim_log.jsonl`. Unlike the archive's parts, its lines have a space after `,` and `:`.

use std::path::Path;

use serde_json::Value;

use crate::error::Result;
use crate::fileio::append_line;
use crate::layout::trim_log_path;
use crate::record::write::escape_line_breaks;
use crate::time::UtcSeconds;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrimLogEntry<'a> {
    pub when: UtcSeconds,
    pub kind: &'a str,
    pub chat_id: i64,
    pub pct: Option<u8>,
    pub parts: Vec<String>,
    pub records: u64,
    pub bytes: u64,
    pub reason: &'a str,
}

impl TrimLogEntry<'_> {
    pub fn line(&self) -> String {
        let quoted = |text: &str| Value::from(text).to_string();
        let parts: Vec<String> = self.parts.iter().map(|part| quoted(part)).collect();
        let pct = self
            .pct
            .map_or_else(|| "null".to_string(), |pct| pct.to_string());
        let line = format!(
            "{{\"when\": {}, \"kind\": {}, \"chat_id\": {}, \"pct\": {pct}, \"parts\": [{}], \
             \"records\": {}, \"bytes\": {}, \"reason\": {}}}\n",
            quoted(&self.when.format_z()),
            quoted(self.kind),
            self.chat_id,
            parts.join(", "),
            self.records,
            self.bytes,
            quoted(self.reason),
        );
        escape_line_breaks(&line)
    }
}

pub(super) fn append(root: &Path, entry: &TrimLogEntry<'_>) -> Result<()> {
    append_line(&trim_log_path(root), entry.line().as_bytes())
}
