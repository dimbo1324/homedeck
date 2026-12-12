//! One chat as a single JSON array, by default in `<root>/_exports/<chat folder>.json`.
//!
//! The result appears only when every part was read to its end. ChatImport could publish part
//! of a chat as the whole of it (audit A1); here any error leaves the previous file alone.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::fileio::{replace_file, temp_path};
use crate::layout::{EXPORTS_DIR, JOURNAL_SUFFIX, list_parts};
use crate::reader::{PartLine, read_part_lines};
use crate::record::Record;
use crate::record::write::json_line_bytes;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportReport {
    pub path: PathBuf,
    pub records: u64,
    /// Lines that hold no record this version knows; they are not in the result.
    pub skipped: u64,
}

pub fn default_export_path(folder: &Path) -> PathBuf {
    let mut name = folder.file_name().unwrap_or_default().to_os_string();
    name.push(".json");
    folder.with_file_name(EXPORTS_DIR).join(name)
}

/// Without `include_names`, sender names and usernames are blank and the raw Telegram object
/// is left out, for a file that is meant to be shared.
pub fn export_json(folder: &Path, out: Option<&Path>, include_names: bool) -> Result<ExportReport> {
    if has_pending_rewrite(folder)? {
        return Err(ChatsError::RewritePending {
            folder: folder.to_path_buf(),
        });
    }
    let target = out.map_or_else(|| default_export_path(folder), Path::to_path_buf);
    if let Some(parent) = target.parent().filter(|path| !path.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|error| ChatsError::io("create", parent, error))?;
    }
    let temp = temp_path(&target);
    let outcome = write_array(folder, &temp, include_names)
        .and_then(|counts| replace_file(&temp, &target).map(|()| counts));
    match outcome {
        Ok((records, skipped)) => Ok(ExportReport {
            path: target,
            records,
            skipped,
        }),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

fn has_pending_rewrite(folder: &Path) -> Result<bool> {
    let failed = |error| ChatsError::io("list", folder, error);
    for entry in fs::read_dir(folder).map_err(failed)? {
        let name = entry.map_err(failed)?.file_name();
        if name.to_string_lossy().ends_with(JOURNAL_SUFFIX) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn write_array(folder: &Path, temp: &Path, include_names: bool) -> Result<(u64, u64)> {
    let failed = |error| ChatsError::io("write", temp, error);
    let mut file = BufWriter::new(File::create_new(temp).map_err(failed)?);
    let (mut records, mut skipped) = (0, 0);
    file.write_all(b"[").map_err(failed)?;
    for part in list_parts(folder)? {
        for line in read_part_lines(&part)? {
            let Some(bytes) = exported(line, include_names) else {
                skipped += 1;
                continue;
            };
            file.write_all(if records == 0 { b"\n" } else { b",\n" })
                .and_then(|()| file.write_all(bytes.trim_ascii_end()))
                .map_err(failed)?;
            records += 1;
        }
    }
    file.write_all(if records == 0 { b"]\n" } else { b"\n]\n" })
        .map_err(failed)?;
    file.into_inner()
        .map_err(|error| failed(error.into_error()))?
        .sync_all()
        .map_err(failed)?;
    Ok((records, skipped))
}

fn exported(line: PartLine, include_names: bool) -> Option<Vec<u8>> {
    let mut record = line.record?;
    if include_names {
        return Some(line.data);
    }
    if let Record::Message(message) = &mut record {
        message.sender_name = None;
        message.sender_username = None;
    }
    Some(json_line_bytes(&record))
}
