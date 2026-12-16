//! Reading month parts. Every reader opens, reads and closes; no file stays open, and a part
//! is streamed line by line, so memory does not grow with its size.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::record::read::decode_line;
use crate::record::{MessageRecord, Record};
use crate::state::ChunkInfo;
use crate::time::UtcSeconds;

pub const EMPTY_CHUNK: ChunkInfo = ChunkInfo {
    records: 0,
    first_id: 0,
    last_id: 0,
    bytes: 0,
};

const TAIL_WINDOW: u64 = 64 * 1024;

/// One non-empty line of a part: its bytes with the newline, and the record, or `None` when
/// the line does not parse (a cut line, or a kind from a newer version). A rewrite carries
/// `data`, never a re-serialised record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartLine {
    pub data: Vec<u8>,
    pub record: Option<Record>,
}

fn is_python_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// Python's `bytes.strip()`: Rust's `trim_ascii` leaves the vertical tab alone.
pub(crate) fn strip(line: &[u8]) -> &[u8] {
    let start = line
        .iter()
        .position(|b| !is_python_space(*b))
        .unwrap_or(line.len());
    let end = line
        .iter()
        .rposition(|b| !is_python_space(*b))
        .map_or(start, |at| at + 1);
    &line[start..end]
}

fn open(path: &Path) -> Result<File> {
    File::open(path).map_err(|error| ChatsError::io("open", path, error))
}

/// The lines of a part, streamed. Yields each non-empty line stripped, with its bytes.
struct Lines {
    reader: BufReader<File>,
    path: PathBuf,
    buffer: Vec<u8>,
    consumed: u64,
}

impl Lines {
    fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            reader: BufReader::new(open(path)?),
            path: path.to_path_buf(),
            buffer: Vec::new(),
            consumed: 0,
        })
    }

    fn next_line(&mut self) -> Result<Option<Vec<u8>>> {
        loop {
            self.buffer.clear();
            let read = self
                .reader
                .read_until(b'\n', &mut self.buffer)
                .map_err(|error| ChatsError::io("read", &self.path, error))?;
            if read == 0 {
                return Ok(None);
            }
            self.consumed += read as u64;
            let line = strip(&self.buffer);
            if !line.is_empty() {
                return Ok(Some(line.to_vec()));
            }
        }
    }
}

/// The records of one part. A line that does not parse (a cut last line) is skipped and
/// counted in [`PartRecords::skipped`].
pub struct PartRecords {
    lines: Lines,
    skipped: usize,
}

impl PartRecords {
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    /// Bytes read so far, including lines that were skipped.
    pub fn bytes_read(&self) -> u64 {
        self.lines.consumed
    }
}

impl Iterator for PartRecords {
    type Item = Result<Record>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.lines.next_line() {
                Err(error) => return Some(Err(error)),
                Ok(None) => return None,
                Ok(Some(line)) => match decode_line(&line) {
                    Some(record) => return Some(Ok(record)),
                    None => self.skipped += 1,
                },
            }
        }
    }
}

pub fn iter_part_records(path: &Path) -> Result<PartRecords> {
    Ok(PartRecords {
        lines: Lines::open(path)?,
        skipped: 0,
    })
}

/// The records of several parts in the order given.
pub fn iter_records(parts: &[PathBuf]) -> impl Iterator<Item = Result<Record>> + use<'_> {
    parts.iter().flat_map(|path| match iter_part_records(path) {
        Ok(records) => Box::new(records) as Box<dyn Iterator<Item = Result<Record>>>,
        Err(error) => Box::new(std::iter::once(Err(error))),
    })
}

/// Every non-empty line with its original bytes (stripped, plus one `\n`).
pub fn read_part_lines(path: &Path) -> Result<Vec<PartLine>> {
    let mut lines = Lines::open(path)?;
    let mut found = Vec::new();
    while let Some(mut line) = lines.next_line()? {
        let record = decode_line(&line);
        line.push(b'\n');
        found.push(PartLine { data: line, record });
    }
    Ok(found)
}

/// The records of the complete lines from byte `start` on, and the offset after the last
/// complete line. A line still being written is left for the next call.
pub fn read_appended(path: &Path, start: u64) -> Result<(Vec<Record>, u64)> {
    let mut file = open(path)?;
    file.seek(SeekFrom::Start(start))
        .map_err(|error| ChatsError::io("read", path, error))?;
    let mut data = Vec::new();
    file.read_to_end(&mut data)
        .map_err(|error| ChatsError::io("read", path, error))?;
    let end = data
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |at| at + 1);
    let records = data[..end]
        .split(|b| *b == b'\n')
        .map(strip)
        .filter(|line| !line.is_empty())
        .filter_map(decode_line)
        .collect();
    Ok((records, start + end as u64))
}

pub fn count_lines(path: &Path) -> Result<usize> {
    let mut lines = Lines::open(path)?;
    let mut count = 0;
    while lines.next_line()?.is_some() {
        count += 1;
    }
    Ok(count)
}

/// Accounting for a part: `base` plus `records`, with the part's size in bytes. `records`
/// counts every record; the ids are those of messages only.
pub fn chunk_info<'a>(
    records: impl IntoIterator<Item = &'a Record>,
    size: u64,
    base: ChunkInfo,
) -> ChunkInfo {
    let mut count = base.records;
    let mut first = (base.first_id != 0).then_some(base.first_id);
    let mut last = (base.first_id != 0).then_some(base.last_id);
    for record in records {
        count += 1;
        if let Record::Message(message) = record {
            first = Some(first.map_or(message.msg_id, |id| id.min(message.msg_id)));
            last = Some(last.map_or(message.msg_id, |id| id.max(message.msg_id)));
        }
    }
    ChunkInfo {
        records: count,
        first_id: first.unwrap_or(0),
        last_id: last.unwrap_or(0),
        bytes: size,
    }
}

/// Accounts for a whole part by reading it. `bytes` is what was read, so it matches the
/// records even when the part grows meanwhile.
pub fn scan_part(path: &Path) -> Result<ChunkInfo> {
    let mut records = iter_part_records(path)?;
    let mut count = 0;
    let mut first: Option<i64> = None;
    let mut last: Option<i64> = None;
    for record in records.by_ref() {
        count += 1;
        if let Record::Message(message) = record? {
            first = Some(first.map_or(message.msg_id, |id| id.min(message.msg_id)));
            last = Some(last.map_or(message.msg_id, |id| id.max(message.msg_id)));
        }
    }
    Ok(ChunkInfo {
        records: count,
        first_id: first.unwrap_or(0),
        last_id: last.unwrap_or(0),
        bytes: records.bytes_read(),
    })
}

/// One message of a chat, looked up in the parts of the month its date falls in. `None` when
/// the chat or the message is not on disk.
pub fn find_message(
    root: &Path,
    chat_id: i64,
    msg_id: i64,
    date: UtcSeconds,
) -> Result<Option<MessageRecord>> {
    let Some(folder) = crate::layout::find_chat_folder(root, chat_id)? else {
        return Ok(None);
    };
    let month = date.month_key();
    let parts: Vec<PathBuf> = crate::layout::list_parts(&folder)?
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(crate::layout::parse_part_name)
                .is_some_and(|(part_month, _)| part_month == month)
        })
        .collect();
    for record in iter_records(&parts) {
        if let Record::Message(message) = record?
            && message.msg_id == msg_id
        {
            return Ok(Some(message));
        }
    }
    Ok(None)
}

/// The first message of the first part that has one. With `skip_unreadable`, a part that
/// cannot be opened or read is passed over instead of failing.
pub fn first_message(paths: &[PathBuf], skip_unreadable: bool) -> Result<Option<MessageRecord>> {
    for path in paths {
        match first_message_of(path) {
            Ok(Some(message)) => return Ok(Some(message)),
            Ok(None) => {}
            Err(_) if skip_unreadable => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

fn first_message_of(path: &Path) -> Result<Option<MessageRecord>> {
    for record in iter_part_records(path)? {
        if let Record::Message(message) = record? {
            return Ok(Some(message));
        }
    }
    Ok(None)
}

/// The date of the last message line, found by reading only the end of the part.
fn newest_in_part(path: &Path) -> Result<Option<UtcSeconds>> {
    let mut file = open(path)?;
    let size = file
        .metadata()
        .map_err(|error| ChatsError::io("inspect", path, error))?
        .len();
    let mut window = TAIL_WINDOW;
    if size == 0 {
        return Ok(None);
    }
    loop {
        let start = size.saturating_sub(window);
        file.seek(SeekFrom::Start(start))
            .map_err(|error| ChatsError::io("read", path, error))?;
        let mut data = Vec::new();
        (&mut file)
            .take(size - start)
            .read_to_end(&mut data)
            .map_err(|error| ChatsError::io("read", path, error))?;
        let mut lines = data.split(|b| *b == b'\n');
        if start > 0 {
            lines.next();
        }
        let lines: Vec<&[u8]> = lines.collect();
        for raw in lines.into_iter().rev() {
            let line = strip(raw);
            if line.is_empty() {
                continue;
            }
            if let Some(Record::Message(message)) = decode_line(line) {
                return Ok(Some(message.date));
            }
        }
        if start == 0 {
            return Ok(None);
        }
        window *= 2;
    }
}

/// The date of the newest stored message: the last message of the last part that has one.
/// Lines ascend by id inside a part, so only the end of a part is read; a part that cannot
/// be read is passed over.
pub fn newest_message_date(paths: &[PathBuf]) -> Option<UtcSeconds> {
    paths
        .iter()
        .rev()
        .find_map(|path| newest_in_part(path).ok().flatten())
}
