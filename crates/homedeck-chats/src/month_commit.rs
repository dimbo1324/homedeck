//! Replacing every part of one month as a single crash-safe step.
//!
//! Each part is atomic on its own, but a month of several parts is not: a crash between two
//! replaces would lose the records that moved from one part into the next. So the new parts
//! are first staged as `.<part>.new`, then a journal `.<month>.commit.json` is written
//! atomically, and only then are the staged files moved into place and the surplus parts
//! deleted. Recovery finishes a journalled commit and drops staged files without a journal.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::{ChatsError, Result};
use crate::fileio::{Fs, atomic_write_with, replace_file_with, unlink_file_with};
use crate::layout::{
    JOURNAL_SUFFIX, MAX_PART_NUMBER, STAGED_SUFFIX, is_month_key, journal_file_name, list_parts,
    parse_part_name, part_file_name, staged_file_name,
};
use crate::record::read::{lenient_int, lenient_str};

pub fn staged_path(folder: &Path, month: &str, number: u16) -> PathBuf {
    folder.join(staged_file_name(&part_file_name(month, number)))
}

pub fn journal_path(folder: &Path, month: &str) -> PathBuf {
    folder.join(journal_file_name(month))
}

pub fn month_parts(folder: &Path, month: &str) -> Result<Vec<PathBuf>> {
    Ok(list_parts(folder)?
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(parse_part_name)
                .is_some_and(|(part_month, _)| part_month == month)
        })
        .collect())
}

fn part_number(path: &Path) -> Option<u16> {
    parse_part_name(path.file_name()?.to_str()?).map(|(_, number)| number)
}

/// Makes `payloads` the parts `001..N` of `month` and deletes any higher part numbers.
pub fn commit_month(fs: &impl Fs, folder: &Path, month: &str, payloads: &[Vec<u8>]) -> Result<()> {
    let first = folder.join(part_file_name(month, 1));
    let existing = month_parts(folder, month)?;
    if payloads.len() == 1 && existing.iter().all(|path| *path == first) {
        return atomic_write_with(fs, &first, &payloads[0]);
    }
    let count = u16::try_from(payloads.len())
        .ok()
        .filter(|count| *count <= MAX_PART_NUMBER)
        .ok_or_else(|| ChatsError::TooManyParts {
            month: month.to_string(),
        })?;
    let mut staged = Vec::with_capacity(payloads.len());
    let outcome = stage(fs, folder, month, payloads, count, &mut staged);
    if outcome.is_err() {
        abandon(fs, &journal_path(folder, month), &staged);
        return outcome;
    }
    finish_commit(fs, folder, month, count)
}

fn stage(
    fs: &impl Fs,
    folder: &Path,
    month: &str,
    payloads: &[Vec<u8>],
    count: u16,
    staged: &mut Vec<PathBuf>,
) -> Result<()> {
    for (number, payload) in (1..=count).zip(payloads) {
        let path = staged_path(folder, month, number);
        atomic_write_with(fs, &path, payload)?;
        staged.push(path);
    }
    let journal = format!("{{\"month\": \"{month}\", \"parts\": {count}}}");
    atomic_write_with(fs, &journal_path(folder, month), journal.as_bytes())
}

/// A commit that failed before it finished: if a journal made it to disk the commit is still
/// completable, so the staged files stay for recovery; without one they are dropped. A file
/// that cannot be removed now is left for the next recovery.
fn abandon(fs: &impl Fs, journal: &Path, staged: &[PathBuf]) {
    if unlink_file_with(fs, journal, true).is_err() {
        return;
    }
    for path in staged {
        let _ = unlink_file_with(fs, path, true);
    }
}

/// Idempotent: moves every staged part into place, drops parts above `count`, then the
/// journal. Safe to run again after a crash at any point.
pub fn finish_commit(fs: &impl Fs, folder: &Path, month: &str, count: u16) -> Result<()> {
    for number in 1..=count {
        let staged = staged_path(folder, month, number);
        if staged.exists() {
            replace_file_with(fs, &staged, &folder.join(part_file_name(month, number)))?;
        }
    }
    for path in month_parts(folder, month)? {
        if part_number(&path).is_some_and(|number| number > count) {
            unlink_file_with(fs, &path, true)?;
        }
    }
    unlink_file_with(fs, &journal_path(folder, month), true)
}

/// `None` is a broken journal. A journal that cannot be read right now is an error instead:
/// dropping it would also drop the staged parts that hold the only copy of moved records.
fn read_journal(path: &Path) -> Result<Option<(String, u16)>> {
    let bytes = fs::read(path).map_err(|error| ChatsError::io("read", path, error))?;
    Ok(parse_journal(&bytes))
}

fn parse_journal(bytes: &[u8]) -> Option<(String, u16)> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let data = value.as_object()?;
    let month = lenient_str(data.get("month")?)?;
    let count = u16::try_from(lenient_int(data.get("parts")?)?).ok()?;
    (is_month_key(&month) && (1..=MAX_PART_NUMBER).contains(&count)).then_some((month, count))
}

/// Finishes an interrupted commit of `month`, if there is one.
pub fn replay_month(fs: &impl Fs, folder: &Path, month: &str) -> Result<()> {
    let path = journal_path(folder, month);
    if path.exists()
        && let Some((month, count)) = read_journal(&path)?
    {
        finish_commit(fs, folder, &month, count)?;
    }
    Ok(())
}

fn hidden_names(folder: &Path, suffix: &str) -> Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(ChatsError::io("list", folder, error)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| ChatsError::io("list", folder, error))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry
            .file_type()
            .map_err(|error| ChatsError::io("inspect", &entry.path(), error))?
            .is_dir();
        if !is_dir && name.len() > suffix.len() && name.starts_with('.') && name.ends_with(suffix) {
            found.push((name, entry.path()));
        }
    }
    found.sort();
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

/// Finishes every journalled commit in the folder and deletes staged parts that never got a
/// journal; returns the months that were completed. A broken journal is dropped on its own,
/// and the staged files of it go with the other leftovers.
pub fn replay_commits(fs: &impl Fs, folder: &Path) -> Result<Vec<String>> {
    let mut finished = Vec::new();
    for journal in hidden_names(folder, JOURNAL_SUFFIX)? {
        match read_journal(&journal)? {
            Some((month, count)) => {
                finish_commit(fs, folder, &month, count)?;
                finished.push(month);
            }
            None => unlink_file_with(fs, &journal, true)?,
        }
    }
    for leftover in hidden_names(folder, &format!(".jsonl{STAGED_SUFFIX}"))? {
        // A leftover that is locked right now is dropped by the next recovery.
        let _ = unlink_file_with(fs, &leftover, true);
    }
    Ok(finished)
}
