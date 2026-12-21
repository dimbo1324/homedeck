//! Compares the parts, `state.json` and the media of every chat, and repairs what recovery
//! can repair.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path};

use crate::error::{ChatsError, Result};
use crate::fileio::unlink_file;
use crate::layout::{
    JOURNAL_SUFFIX, MEDIA_DIR, PART_EXTENSION, STAGED_SUFFIX, STATE_FILE, is_month_key,
    iter_chat_folders, list_parts, parse_part_name,
};
use crate::lock::ArchiveLock;
use crate::media_files::{list_media, media_msg_id};
use crate::reader::{read_part_lines, scan_part};
use crate::record::Record;
use crate::recover::recover_chat;
use crate::state::{ChatState, load_state};
use crate::time::UtcSeconds;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckIssue {
    pub chat_id: Option<i64>,
    pub folder: String,
    pub severity: Severity,
    pub message: String,
}

const REPAIRED: &str = "repaired: ";

impl CheckIssue {
    /// The damage was found and put right; the rest of `message` says what it was.
    pub fn is_repaired(&self) -> bool {
        self.severity == Severity::Info && self.message.starts_with(REPAIRED)
    }
}

/// Reads only. Safe beside a writer, although a chat being written to may show a difference
/// that is gone a moment later.
pub fn check(root: &Path) -> Result<Vec<CheckIssue>> {
    run(root, None)
}

/// Checks, repairs what recovery can, and checks the repaired chats again.
pub fn repair(lock: &ArchiveLock, now: UtcSeconds) -> Result<Vec<CheckIssue>> {
    run(lock.root(), Some(now))
}

fn run(root: &Path, repair_at: Option<UtcSeconds>) -> Result<Vec<CheckIssue>> {
    let mut issues = Vec::new();
    for folder in iter_chat_folders(root)? {
        issues.extend(check_folder(&folder, repair_at));
    }
    issues.sort_by(|a, b| (&a.folder, a.severity).cmp(&(&b.folder, b.severity)));
    Ok(issues)
}

struct Analysis {
    folder: String,
    chat_id: Option<i64>,
    issues: Vec<(CheckIssue, bool)>,
}

impl Analysis {
    fn add(&mut self, severity: Severity, fixable: bool, message: String) {
        let issue = CheckIssue {
            chat_id: self.chat_id,
            folder: self.folder.clone(),
            severity,
            message,
        };
        self.issues.push((issue, fixable));
    }
}

fn folder_name(folder: &Path) -> String {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn file_names(folder: &Path) -> Result<Vec<String>> {
    let failed = |error| ChatsError::io("list", folder, error);
    let mut names = Vec::new();
    for entry in fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        if entry.file_type().is_ok_and(|kind| kind.is_file()) {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    Ok(names)
}

fn check_folder(folder: &Path, repair_at: Option<UtcSeconds>) -> Vec<CheckIssue> {
    let mut first = analyse(folder);
    let fixable: Vec<String> = first
        .issues
        .iter()
        .filter(|(_, fixable)| *fixable)
        .map(|(issue, _)| issue.message.clone())
        .collect();
    let Some(now) = repair_at.filter(|_| !fixable.is_empty()) else {
        return first.issues.into_iter().map(|(issue, _)| issue).collect();
    };
    let fallback = first.chat_id.or_else(|| {
        let (_, id) = first.folder.rsplit_once('_')?;
        id.parse().ok()
    });
    if let Err(error) = remove_temporaries(folder)
        .and_then(|()| recover_chat(folder, now, fallback, None).map(drop))
    {
        first.add(Severity::Error, false, format!("repair failed: {error}"));
        return first.issues.into_iter().map(|(issue, _)| issue).collect();
    }
    let after = analyse(folder);
    let mut issues: Vec<CheckIssue> = fixable
        .into_iter()
        .filter(|message| {
            after
                .issues
                .iter()
                .all(|(issue, _)| issue.message != *message)
        })
        .map(|message| CheckIssue {
            chat_id: after.chat_id,
            folder: after.folder.clone(),
            severity: Severity::Info,
            message: format!("{REPAIRED}{message}"),
        })
        .collect();
    issues.extend(after.issues.into_iter().map(|(issue, _)| issue));
    issues
}

/// Recovery needs a state or a chat id; a folder with nothing but leftovers has neither.
fn remove_temporaries(folder: &Path) -> Result<()> {
    for name in file_names(folder)? {
        if is_temporary(&name) {
            unlink_file(&folder.join(name), true)?;
        }
    }
    Ok(())
}

fn is_temporary(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(".tmp")
}

fn analyse(folder: &Path) -> Analysis {
    let mut found = Analysis {
        folder: folder_name(folder),
        chat_id: None,
        issues: Vec::new(),
    };
    if let Err(error) = analyse_into(folder, &mut found) {
        found.add(Severity::Error, false, format!("{error}; try again"));
    }
    found
}

fn analyse_into(folder: &Path, found: &mut Analysis) -> Result<()> {
    let names = file_names(folder)?;
    if !names.iter().any(|name| name == STATE_FILE) && list_parts(folder)?.is_empty() {
        found.add(
            Severity::Warning,
            false,
            "not a chat folder; left alone".to_string(),
        );
        return Ok(());
    }
    let (state, unreadable) = match load_state(folder) {
        Ok(state) => (state, None),
        Err(error) => (None, Some(error)),
    };
    found.chat_id = state.as_ref().map(|state| state.chat_id);
    for name in &names {
        if name.ends_with(PART_EXTENSION)
            && !name.starts_with('.')
            && parse_part_name(name).is_none()
        {
            found.add(
                Severity::Warning,
                false,
                format!("{name}: name does not match YYYY-MM_NNN.jsonl"),
            );
        }
    }
    let max_id = check_parts(folder, found)?;
    if let Some(error) = unreadable {
        found.add(Severity::Error, false, format!("{error}; try again"));
        return Ok(());
    }
    for name in &names {
        if is_temporary(name) {
            found.add(
                Severity::Info,
                true,
                format!("{name}: leftover temporary file"),
            );
        } else if name.starts_with('.') && name.ends_with(JOURNAL_SUFFIX) {
            found.add(
                Severity::Error,
                true,
                format!("{name}: a rewrite of the month was interrupted"),
            );
        } else if name.starts_with('.')
            && name.ends_with(&format!("{PART_EXTENSION}{STAGED_SUFFIX}"))
        {
            found.add(
                Severity::Warning,
                true,
                format!("{name}: a prepared part that was never used"),
            );
        }
    }
    match state {
        Some(state) => compare_state(folder, &state, max_id, found),
        None => {
            let kind = if names.iter().any(|name| name == STATE_FILE) {
                "unparsable"
            } else {
                "missing"
            };
            found.add(Severity::Error, true, format!("{STATE_FILE} is {kind}"));
            Ok(())
        }
    }
}

/// Goes through the parts and returns the highest message id.
fn check_parts(folder: &Path, found: &mut Analysis) -> Result<i64> {
    let mut seen = BTreeSet::new();
    let mut saved = BTreeSet::new();
    let (mut duplicates, mut missing_media, mut max_id) = (0, 0, 0);
    let mut previous: Option<(String, i64)> = None;
    for path in list_parts(folder)? {
        let name = folder_name(&path);
        let lines = read_part_lines(&path)?;
        let (mut first_id, mut last_id, mut unordered) = (0, 0, 0);
        let bad = lines.iter().filter(|line| line.record.is_none()).count();
        let only_last = bad == 1 && lines.last().is_some_and(|line| line.record.is_none());
        for record in lines.iter().filter_map(|line| line.record.as_ref()) {
            found.chat_id = found.chat_id.or(Some(record.chat_id()));
            match record {
                Record::MediaSaved(medium) => {
                    if !is_media_file(folder, &medium.file) {
                        missing_media += 1;
                    }
                    saved.insert(medium.msg_id);
                }
                Record::Message(message) => {
                    if first_id == 0 {
                        first_id = message.msg_id;
                    }
                    if message.msg_id < last_id {
                        unordered += 1;
                    }
                    last_id = last_id.max(message.msg_id);
                    if !seen.insert(message.msg_id) {
                        duplicates += 1;
                    }
                }
                Record::Edit(_) | Record::Delete(_) => {}
            }
        }
        max_id = max_id.max(last_id);
        if bad > 0 {
            let note = if only_last {
                ""
            } else {
                " (more than the last line; fix by hand)"
            };
            found.add(
                Severity::Error,
                only_last,
                format!("{name}: {bad} unparsable line(s){note}"),
            );
        }
        if unordered > 0 {
            found.add(
                Severity::Warning,
                false,
                format!("{name}: {unordered} message(s) out of id order"),
            );
        }
        if let Some((month, _)) = parse_part_name(&name)
            && first_id != 0
        {
            if previous
                .as_ref()
                .is_some_and(|(other, last)| other == month && first_id < *last)
            {
                found.add(
                    Severity::Warning,
                    false,
                    format!("{name}: first id {first_id} is below the previous part's last id"),
                );
            }
            previous = Some((month.to_string(), last_id));
        }
    }
    if duplicates > 0 {
        found.add(
            Severity::Warning,
            false,
            format!("{duplicates} duplicate message record(s)"),
        );
    }
    if missing_media > 0 {
        found.add(
            Severity::Warning,
            false,
            format!("{missing_media} saved media file(s) are missing"),
        );
    }
    let orphans = orphan_media(folder, &saved)?;
    if orphans > 0 {
        found.add(
            Severity::Info,
            false,
            format!("{orphans} media file(s) no record names"),
        );
    }
    Ok(max_id)
}

/// A path from a record may be hostile, so only one that stays inside the chat folder counts.
fn is_media_file(folder: &Path, file: &str) -> bool {
    let relative = Path::new(file);
    relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
        && folder.join(relative).is_file()
}

fn orphan_media(folder: &Path, saved: &BTreeSet<i64>) -> Result<usize> {
    let Ok(months) = fs::read_dir(folder.join(MEDIA_DIR)) else {
        return Ok(0);
    };
    let mut orphans = 0;
    for month in months.filter_map(std::result::Result::ok) {
        let month = month.file_name().to_string_lossy().into_owned();
        if !is_month_key(&month) {
            continue;
        }
        orphans += list_media(folder, &month)?
            .iter()
            .filter(|path| media_msg_id(&folder_name(path)).is_none_or(|id| !saved.contains(&id)))
            .count();
    }
    Ok(orphans)
}

fn compare_state(
    folder: &Path,
    state: &ChatState,
    max_id: i64,
    found: &mut Analysis,
) -> Result<()> {
    let on_disk: BTreeMap<String, _> = list_parts(folder)?
        .into_iter()
        .map(|path| (folder_name(&path).replace(PART_EXTENSION, ""), path))
        .collect();
    for key in state
        .chunks
        .keys()
        .filter(|key| !on_disk.contains_key(*key))
    {
        found.add(
            Severity::Error,
            true,
            format!("{key}: listed in state.json but the file is missing"),
        );
    }
    for (key, path) in &on_disk {
        let Some(recorded) = state.chunks.get(key) else {
            found.add(
                Severity::Error,
                true,
                format!("{key}: file is not listed in state.json"),
            );
            continue;
        };
        let actual = scan_part(path)?;
        for (what, listed, real) in [
            ("records", recorded.records, actual.records),
            ("bytes", recorded.bytes, actual.bytes),
        ] {
            if listed != real {
                found.add(
                    Severity::Error,
                    true,
                    format!("{key}: state.json has {listed} {what}, the file has {real}"),
                );
            }
        }
    }
    if state.last_id < max_id {
        found.add(
            Severity::Error,
            true,
            format!(
                "last_id {} is below the highest id {max_id} in the files",
                state.last_id
            ),
        );
    }
    Ok(())
}
