//! Reads the central directory of a ZIP to find members that are links.
//!
//! `homedeck-archive` writes any member of a ZIP as a plain file, so a symbolic link in a
//! pack would arrive as a small file holding the link's target and look like data. A pack has
//! no use for links, and one is the sign of an archive made to be hostile, so it is refused
//! before anything is extracted. ZIP64 is not read: a pack that needs it is refused too.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::{PacksError, Result};

const END_SIGNATURE: u32 = 0x0605_4b50;
const ENTRY_SIGNATURE: u32 = 0x0201_4b50;
const END_RECORD_BYTES: u64 = 22;
const MAX_COMMENT_BYTES: u64 = 65_535;
const MAX_DIRECTORY_BYTES: u32 = 64 * 1024 * 1024;
const ENTRY_FIXED_BYTES: usize = 46;
const HOST_UNIX: u8 = 3;
const UNIX_TYPE_MASK: u32 = 0o170_000;
const UNIX_FILE: u32 = 0o100_000;
const UNIX_DIRECTORY: u32 = 0o040_000;
const WINDOWS_REPARSE_POINT: u32 = 0x400;

fn le16(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn le32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

fn refuse(text: &str) -> PacksError {
    PacksError::Unsafe(text.to_string())
}

/// Errors on a member that is a link or a special file; `Ok` for anything else, including a
/// file that is not a ZIP, which the extractor will report in its own words.
pub(super) fn reject_links(archive: &Path) -> Result<()> {
    let read = |source| PacksError::io("read", archive, source);
    let mut file = File::open(archive).map_err(read)?;
    let size = file.metadata().map_err(read)?.len();
    let tail_len = size.min(END_RECORD_BYTES + MAX_COMMENT_BYTES);
    file.seek(SeekFrom::Start(size - tail_len)).map_err(read)?;
    let mut tail = vec![0_u8; usize::try_from(tail_len).unwrap_or(0)];
    file.read_exact(&mut tail).map_err(read)?;
    let Some(end) = (0..tail.len().saturating_sub(END_RECORD_BYTES as usize - 1))
        .rev()
        .find(|at| le32(&tail, *at) == END_SIGNATURE)
    else {
        return Ok(());
    };
    let (entries, length, offset) = (
        le16(&tail, end + 10),
        le32(&tail, end + 12),
        le32(&tail, end + 16),
    );
    if entries == u16::MAX || length == u32::MAX || offset == u32::MAX {
        return Err(refuse("a ZIP64 archive"));
    }
    if length > MAX_DIRECTORY_BYTES || u64::from(offset) + u64::from(length) > size {
        return Err(refuse("a damaged ZIP directory"));
    }
    file.seek(SeekFrom::Start(u64::from(offset)))
        .map_err(read)?;
    let mut directory = vec![0_u8; length as usize];
    file.read_exact(&mut directory).map_err(read)?;
    let mut at = 0;
    for _ in 0..entries {
        if at + ENTRY_FIXED_BYTES > directory.len() || le32(&directory, at) != ENTRY_SIGNATURE {
            return Err(refuse("a damaged ZIP directory"));
        }
        let host = directory[at + 5];
        let attributes = le32(&directory, at + 38);
        let name_len = usize::from(le16(&directory, at + 28));
        let extra_len = usize::from(le16(&directory, at + 30));
        let comment_len = usize::from(le16(&directory, at + 32));
        let name_end = at + ENTRY_FIXED_BYTES + name_len;
        if name_end + extra_len + comment_len > directory.len() {
            return Err(refuse("a damaged ZIP directory"));
        }
        let name =
            String::from_utf8_lossy(&directory[at + ENTRY_FIXED_BYTES..name_end]).into_owned();
        let mode = attributes >> 16;
        let unix_special = host == HOST_UNIX
            && mode != 0
            && !matches!(mode & UNIX_TYPE_MASK, UNIX_FILE | UNIX_DIRECTORY | 0);
        if unix_special || (host != HOST_UNIX && attributes & WINDOWS_REPARSE_POINT != 0) {
            return Err(refuse(&format!("{name} is a link or a special file")));
        }
        at = name_end + extra_len + comment_len;
    }
    Ok(())
}
