//! Reading a part from where the last pass stopped, and noticing that it was rewritten.
//!
//! Same idea as the desktop's incremental pass (`homedeck-knowledge`): a mark is the offset
//! after the last whole line plus checksums of the first and the last 4 KiB read. A part that
//! no longer begins with the bytes that were indexed, or ends them differently, was rewritten
//! (a backfill merged older messages in, a trim cut the oldest) and is read again whole.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const BLOCK_BYTES: u64 = 1024 * 1024;
const WINDOW: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Mark {
    pub(crate) offset: u64,
    pub(crate) head_crc: u32,
    pub(crate) tail_crc: u32,
}

#[derive(Debug)]
pub(crate) struct PartCursor {
    path: PathBuf,
    offset: u64,
    head: Vec<u8>,
    tail: Vec<u8>,
}

impl PartCursor {
    pub(crate) fn start(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            offset: 0,
            head: Vec::new(),
            tail: Vec::new(),
        }
    }

    /// `None` when the part is shorter than the mark or no longer begins and ends the way it
    /// did when the mark was taken.
    pub(crate) fn resume(path: &Path, mark: Mark) -> io::Result<Option<Self>> {
        let size = std::fs::metadata(path)?.len();
        if size < mark.offset {
            return Ok(None);
        }
        let window = mark.offset.min(WINDOW as u64);
        let mut file = File::open(path)?;
        let head = read_up_to(&mut file, window)?;
        file.seek(SeekFrom::Start(mark.offset - window))?;
        let tail = read_up_to(&mut file, window)?;
        let unchanged =
            crc32fast::hash(&head) == mark.head_crc && crc32fast::hash(&tail) == mark.tail_crc;
        Ok(unchanged.then(|| Self {
            path: path.to_path_buf(),
            offset: mark.offset,
            head,
            tail,
        }))
    }

    /// Up to `max_lines` complete lines (without their `\n`) from the offset on; empty when
    /// nothing whole is left. A last line without its `\n` is still being written and stays
    /// unread.
    pub(crate) fn read_lines(&mut self, max_lines: usize) -> io::Result<Vec<Vec<u8>>> {
        let mut limit = BLOCK_BYTES;
        let mut data = read_from(&self.path, self.offset, limit)?;
        while !data.contains(&b'\n') && data.len() as u64 == limit {
            limit *= 2;
            data = read_from(&self.path, self.offset, limit)?;
        }
        let mut lines = Vec::new();
        let mut end = 0;
        while lines.len() < max_lines {
            let Some(length) = data[end..].iter().position(|byte| *byte == b'\n') else {
                break;
            };
            lines.push(data[end..end + length].to_vec());
            end += length + 1;
        }
        if end == 0 {
            return Ok(lines);
        }
        let chunk = &data[..end];
        self.offset += end as u64;
        let missing = WINDOW - self.head.len();
        self.head
            .extend_from_slice(&chunk[..chunk.len().min(missing)]);
        self.tail.extend_from_slice(chunk);
        let surplus = self.tail.len().saturating_sub(WINDOW);
        self.tail.drain(..surplus);
        Ok(lines)
    }

    pub(crate) fn mark(&self) -> Mark {
        Mark {
            offset: self.offset,
            head_crc: crc32fast::hash(&self.head),
            tail_crc: crc32fast::hash(&self.tail),
        }
    }
}

fn read_from(path: &Path, offset: u64, limit: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    read_up_to(&mut file, limit)
}

fn read_up_to(file: &mut File, limit: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    file.take(limit).read_to_end(&mut data)?;
    Ok(data)
}

#[cfg(test)]
mod tests;
