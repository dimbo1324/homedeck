//! Reading a part from where the index stopped, and noticing that it was rewritten.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const BLOCK_BYTES: u64 = 1024 * 1024;
const WINDOW: usize = 4096;
/// The size in the mark of a part left half read, so it never looks up to date.
const UNFINISHED: i64 = -1;

/// How far a part is indexed: `offset` bytes of whole lines, the size and time seen then,
/// and checksums of the first and last bytes before `offset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PartMark {
    pub part: String,
    pub offset: u64,
    pub size: i64,
    pub mtime_ns: i64,
    pub head_crc: u32,
    pub tail_crc: u32,
}

#[derive(Debug, Clone)]
pub(super) struct PartInfo {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mtime_ns: i64,
}

impl PartInfo {
    pub(super) fn matches(&self, mark: &PartMark) -> bool {
        i64::try_from(self.size) == Ok(mark.size) && self.mtime_ns == mark.mtime_ns
    }
}

#[derive(Debug)]
pub(super) struct PartCursor {
    info: PartInfo,
    offset: u64,
    head: Vec<u8>,
    tail: Vec<u8>,
}

impl PartCursor {
    pub(super) fn start(info: PartInfo) -> Self {
        Self {
            info,
            offset: 0,
            head: Vec::new(),
            tail: Vec::new(),
        }
    }

    /// `None` when the part no longer begins with the bytes that were indexed.
    pub(super) fn resume(info: PartInfo, mark: &PartMark) -> io::Result<Option<Self>> {
        if info.size < mark.offset {
            return Ok(None);
        }
        let window = mark.offset.min(WINDOW as u64);
        let mut file = File::open(&info.path)?;
        let head = read_up_to(&mut file, window)?;
        file.seek(SeekFrom::Start(mark.offset - window))?;
        let tail = read_up_to(&mut file, window)?;
        let same =
            crc32fast::hash(&head) == mark.head_crc && crc32fast::hash(&tail) == mark.tail_crc;
        Ok(same.then_some(Self {
            info,
            offset: mark.offset,
            head,
            tail,
        }))
    }

    /// Up to `max_lines` complete lines from the offset on; `None` when none is left. A last
    /// line without its `\n` is still being written and stays unread.
    pub(super) fn read_lines(&mut self, max_lines: usize) -> io::Result<Option<Vec<Vec<u8>>>> {
        let mut data = read_from(&self.info.path, self.offset, BLOCK_BYTES)?;
        let mut limit = BLOCK_BYTES;
        while !data.contains(&b'\n') && data.len() as u64 == limit {
            limit *= 2;
            data = read_from(&self.info.path, self.offset, limit)?;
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
            return Ok(None);
        }
        let chunk = &data[..end];
        self.offset += end as u64;
        let missing = WINDOW - self.head.len();
        self.head
            .extend_from_slice(&chunk[..chunk.len().min(missing)]);
        self.tail.extend_from_slice(chunk);
        let surplus = self.tail.len().saturating_sub(WINDOW);
        self.tail.drain(..surplus);
        Ok(Some(lines))
    }

    pub(super) fn mark(&self, complete: bool) -> PartMark {
        PartMark {
            part: self.info.name.clone(),
            offset: self.offset,
            size: if complete {
                i64::try_from(self.info.size).unwrap_or(UNFINISHED)
            } else {
                UNFINISHED
            },
            mtime_ns: self.info.mtime_ns,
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
