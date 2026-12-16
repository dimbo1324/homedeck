//! `homedeck knowledge notes`: the notes in `knowledge.sqlite`. Reading never creates the file;
//! only `create` does.

use std::path::PathBuf;

use homedeck_chats::UtcSeconds;
use homedeck_core::AppPaths;
use homedeck_knowledge::userdata::{
    Note, NoteSearch, NoteSource, NoteWrite, UserData, user_data_path,
};
use serde::Serialize;

use super::index::now;
use super::printable;
use crate::cli::{
    NoteIdArgs, NotesArgs, NotesCommand, NotesCreateArgs, NotesDeleteArgs, NotesListArgs,
    NotesSearchArgs,
};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

const SECONDS_PER_DAY: i64 = 86_400;

pub(super) fn run(args: &NotesArgs, format: Format) -> Result<Outcome> {
    match &args.command {
        NotesCommand::List(args) => list(args, format),
        NotesCommand::Show(args) => show(args, format),
        NotesCommand::Search(args) => search(args, format),
        NotesCommand::Create(args) => create(args, format),
        NotesCommand::Delete(args) => delete(args, format),
    }
}

fn notes_file() -> Result<PathBuf> {
    let paths = AppPaths::resolve().map_err(CliError::from)?;
    Ok(user_data_path(paths.data_dir()))
}

/// The notes database if there is one; reading must not make one.
fn open_existing() -> Result<Option<UserData>> {
    let path = notes_file()?;
    if !path.is_file() {
        return Ok(None);
    }
    UserData::open(&path, now().0)
        .map(Some)
        .map_err(CliError::from_display)
}

#[derive(Serialize)]
struct NoteLine {
    id: String,
    title: String,
    tags: Vec<String>,
    origin: &'static str,
    pack: String,
    valid_from: Option<String>,
    valid_to: Option<String>,
    outdated: bool,
    updated_at: String,
    sources: Vec<String>,
}

fn line_of(note: &Note, outdated: bool) -> NoteLine {
    let moment = |seconds: i64| UtcSeconds(seconds).format_z();
    NoteLine {
        id: note.id.clone(),
        title: note.title.clone(),
        tags: note.tags.clone(),
        origin: match note.origin {
            homedeck_knowledge::userdata::NoteOrigin::Manual => "manual",
            homedeck_knowledge::userdata::NoteOrigin::Assistant => "assistant",
        },
        pack: note.pack_id.clone(),
        valid_from: note.valid_from.map(moment),
        valid_to: note.valid_to.map(moment),
        outdated,
        updated_at: moment(note.updated_at),
        sources: note
            .sources
            .iter()
            .map(|source| format!("c:{}:{}", source.chat_id, source.msg_id))
            .collect(),
    }
}

fn is_outdated(note: &Note) -> bool {
    note.valid_to.is_some_and(|to| to < now().0)
}

#[derive(Serialize)]
struct NotesPayload {
    notes: Vec<NoteLine>,
}

fn print_lines(lines: &[NoteLine]) {
    for note in lines {
        output::line(format!(
            "{}  {}{}",
            note.id,
            printable(&note.title),
            if note.outdated { "  (outdated)" } else { "" }
        ));
    }
    if lines.is_empty() {
        output::line("No notes.");
    }
}

fn list(args: &NotesListArgs, format: Format) -> Result<Outcome> {
    let notes = match open_existing()? {
        Some(data) => data
            .notes(None, args.limit, args.offset)
            .map_err(CliError::from_display)?,
        None => Vec::new(),
    };
    let lines: Vec<NoteLine> = notes
        .iter()
        .map(|note| line_of(note, is_outdated(note)))
        .collect();
    emit(format, "knowledge_notes_list", lines)
}

fn emit(format: Format, command: &'static str, lines: Vec<NoteLine>) -> Result<Outcome> {
    if format.is_json() {
        output::emit_json(command, NotesPayload { notes: lines })?;
    } else {
        print_lines(&lines);
    }
    Ok(Outcome::Success)
}

fn search(args: &NotesSearchArgs, format: Format) -> Result<Outcome> {
    let lines = match open_existing()? {
        Some(data) => {
            let search = NoteSearch {
                query: &args.query,
                tags: &args.tag,
                include_outdated: !args.current_only,
                limit: args.limit,
            };
            data.search_notes(&search, now().0)
                .map_err(CliError::from_display)?
                .iter()
                .map(|hit| line_of(&hit.note, hit.outdated))
                .collect()
        }
        None => Vec::new(),
    };
    emit(format, "knowledge_notes_search", lines)
}

#[derive(Serialize)]
struct ShownNote {
    #[serde(flatten)]
    note: NoteLine,
    body: String,
}

/// The text of a note keeps its line breaks and loses every other control character.
fn block(text: &str) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

fn show(args: &NoteIdArgs, format: Format) -> Result<Outcome> {
    let note = open_existing()?
        .map(|data| data.note(&args.id))
        .transpose()
        .map_err(CliError::from_display)?
        .flatten()
        .ok_or_else(|| CliError::message(format!("there is no note {}", args.id)))?;
    let line = line_of(&note, is_outdated(&note));
    if format.is_json() {
        output::emit_json(
            "knowledge_notes_show",
            ShownNote {
                note: line,
                body: note.body,
            },
        )?;
        return Ok(Outcome::Success);
    }
    output::line(format!(
        "{}{}",
        printable(&note.title),
        if line.outdated { "  (outdated)" } else { "" }
    ));
    output::line(block(&note.body));
    for source in &line.sources {
        output::line(format!("  based on [{source}]"));
    }
    Ok(Outcome::Success)
}

fn parse_source(text: &str) -> Result<NoteSource> {
    let parsed = text
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .strip_prefix("c:")
        .and_then(|rest| rest.rsplit_once(':'))
        .and_then(|(chat, msg)| Some((chat.parse().ok()?, msg.parse().ok()?)));
    parsed
        .map(|(chat_id, msg_id)| NoteSource { chat_id, msg_id })
        .ok_or_else(|| CliError::message(format!("{text:?} is not a message like c:-100123:45")))
}

/// A date or a full ISO time. A bare date is UTC midnight, or the last second of the day when
/// it ends a validity.
fn parse_bound(text: &str, ends_the_day: bool) -> Result<i64> {
    if let Some(moment) = UtcSeconds::parse(text) {
        return Ok(moment.0);
    }
    UtcSeconds::parse(&format!("{text}T00:00:00Z"))
        .map(|start| start.0 + if ends_the_day { SECONDS_PER_DAY - 1 } else { 0 })
        .ok_or_else(|| CliError::message(format!("{text:?} is not a date like 2026-10-01")))
}

fn create(args: &NotesCreateArgs, format: Format) -> Result<Outcome> {
    let sources = args
        .source
        .iter()
        .map(|text| parse_source(text))
        .collect::<Result<Vec<_>>>()?;
    let write = NoteWrite {
        tags: args.tag.clone(),
        valid_from: args
            .valid_from
            .as_deref()
            .map(|text| parse_bound(text, false))
            .transpose()?,
        valid_to: args
            .valid_to
            .as_deref()
            .map(|text| parse_bound(text, true))
            .transpose()?,
        sources,
        ..NoteWrite::new(&args.title, &args.body)
    };
    write.check().map_err(CliError::from_display)?;
    let mut data = UserData::open(&notes_file()?, now().0).map_err(CliError::from_display)?;
    let note = data
        .create_note(&write, now().0)
        .map_err(CliError::from_display)?;
    let line = line_of(&note, false);
    if format.is_json() {
        output::emit_json(
            "knowledge_notes_create",
            ShownNote {
                note: line,
                body: note.body,
            },
        )?;
    } else {
        output::line(format!("Saved note {}.", note.id));
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct Deleted {
    applied: bool,
    id: String,
    title: String,
}

fn delete(args: &NotesDeleteArgs, format: Format) -> Result<Outcome> {
    let mut data = open_existing()?
        .ok_or_else(|| CliError::message(format!("there is no note {}", args.id)))?;
    let note = data
        .note(&args.id)
        .map_err(CliError::from_display)?
        .ok_or_else(|| CliError::message(format!("there is no note {}", args.id)))?;
    if args.yes {
        data.delete_note(&args.id).map_err(CliError::from_display)?;
    }
    let report = Deleted {
        applied: args.yes,
        id: note.id.clone(),
        title: note.title.clone(),
    };
    if format.is_json() {
        output::emit_json("knowledge_notes_delete", report)?;
    } else if args.yes {
        output::line(format!("Deleted the note {:?}.", printable(&note.title)));
    } else {
        output::line(format!(
            "Would delete the note {:?}. Add --yes to delete; this cannot be undone.",
            printable(&note.title)
        ));
    }
    Ok(Outcome::Success)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_is_read_with_or_without_brackets_and_nothing_else() {
        let source = parse_source("[c:-1001:45]").expect("a source");
        assert_eq!((source.chat_id, source.msg_id), (-1001, 45));
        assert!(parse_source("c:7:8").is_ok());
        for bad in ["", "c:1", "x:1:2", "c:a:2", "c:1:2:3x"] {
            assert!(parse_source(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_bare_date_starts_a_validity_at_midnight_and_ends_it_at_the_last_second() {
        let start = parse_bound("2026-10-01", false).expect("a date");
        let end = parse_bound("2026-10-01", true).expect("a date");
        assert_eq!(end - start, SECONDS_PER_DAY - 1);
        assert_eq!(
            parse_bound("2026-10-01T12:00:00Z", true).expect("a time"),
            start + 43_200
        );
        assert!(parse_bound("someday", false).is_err());
    }

    #[test]
    fn a_note_keeps_its_line_breaks_and_loses_escape_sequences() {
        assert_eq!(block("a\u{1b}[2Jb\nc\u{9b}d"), "a[2Jb\ncd");
    }
}
