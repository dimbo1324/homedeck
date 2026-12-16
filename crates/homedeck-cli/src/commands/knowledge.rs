//! `homedeck knowledge`: search in the Telegram archive. Local only.
//!
//! A search first brings the index up to date, which costs one `stat` per part when nothing
//! changed. When another homedeck is doing that already, the index is read as it is.

use std::path::{Path, PathBuf};

use homedeck_chats::UtcSeconds;
use homedeck_chats::archive_settings;
use homedeck_core::{AppPaths, CancellationToken};
use homedeck_knowledge::KnowledgeError;
use homedeck_knowledge::index::{
    Context, IndexBuilder, IndexReader, IndexWriter, Progress, SearchPage, SearchRequest, Sort,
    index_path_for, live_index_path,
};
use homedeck_knowledge::period::PeriodContext;
use homedeck_knowledge::topics::TopicSet;
use serde::Serialize;

use crate::cli::{
    ArchiveArgs, KnowledgeArgs, KnowledgeCommand, KnowledgeContextArgs, KnowledgeSearchArgs,
    SortArg,
};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

/// Steps between two progress lines of a long build.
const REPORT_EVERY: usize = 25;

pub(crate) fn run(args: &KnowledgeArgs, format: Format) -> Result<Outcome> {
    match &args.command {
        KnowledgeCommand::Search(args) => search(args, format),
        KnowledgeCommand::Context(args) => context(args, format),
        KnowledgeCommand::Reindex(args) => reindex(args, format),
    }
}

#[derive(Debug)]
pub(crate) struct Location {
    pub root: PathBuf,
    pub index: PathBuf,
}

pub(crate) fn locate(args: &ArchiveArgs) -> Result<Location> {
    let paths = AppPaths::resolve()?;
    locate_in(
        args.archive.as_deref(),
        paths.settings_dir(),
        paths.data_dir(),
        homedeck_core::desktop_dir().as_deref(),
    )
}

/// `--archive` wins; without it the archive is the one the application is set to read: the
/// demo, the folder chosen in its settings, or ChatImport's place on the Desktop.
fn locate_in(
    archive: Option<&Path>,
    settings_dir: &Path,
    data_dir: &Path,
    desktop: Option<&Path>,
) -> Result<Location> {
    if let Some(folder) = archive {
        let root = super::resolve_project_root(folder)?;
        return Ok(Location {
            index: index_path_for(data_dir, &root),
            root,
        });
    }
    let settings = archive_settings::load(settings_dir).map_err(CliError::from_display)?;
    let chosen = settings.use_demo || settings.archive_root.is_some();
    let Some(desktop) = desktop.or(chosen.then_some(Path::new(""))) else {
        return Err(CliError::message(
            "cannot find the Desktop; name a folder with --archive",
        ));
    };
    let active = archive_settings::active_archive(&settings, desktop, data_dir);
    if !active.root.is_dir() {
        return Err(CliError::message(if active.is_demo() {
            "the demo archive has not been made yet; open it in the Telegram module of the \
             application, or name a folder with --archive"
                .to_string()
        } else {
            format!(
                "there is no archive at {}; name a folder with --archive",
                active.root.display()
            )
        }));
    }
    let index = if active.is_demo() {
        index_path_for(data_dir, &active.root)
    } else {
        live_index_path(data_dir)
    };
    Ok(Location {
        index,
        root: active.root,
    })
}

fn now() -> UtcSeconds {
    UtcSeconds(homedeck_core::time::unix_timestamp_now())
}

/// Hands the writer the topics of `topics.toml`. A file that cannot be read is reported and
/// the pass goes on: the search works, only `topic:` has nothing to answer with.
fn load_topics(writer: &mut IndexWriter, cancel: &CancellationToken) -> Result<()> {
    let paths = AppPaths::resolve().map_err(CliError::from)?;
    match TopicSet::load(paths.settings_dir()) {
        Ok(topics) => {
            writer.set_topics(topics, cancel)?;
        }
        Err(error) => output::note(format!("warning: {error}; topics are left out")),
    }
    Ok(())
}

fn index(writer: &mut IndexWriter, root: &Path) -> Result<Option<Progress>> {
    let cancel = super::interrupt::cancelled_by_signals();
    load_topics(writer, &cancel)?;
    let mut last = None;
    let mut steps = 0;
    let finished = IndexBuilder::new(writer, root).run_pass(now(), &cancel, |progress| {
        steps += 1;
        if progress.more && steps % REPORT_EVERY == 0 {
            output::note(format!(
                "indexing: {} of about {}",
                progress.indexed, progress.total
            ));
        }
        last = Some(progress);
    })?;
    if !finished {
        return Err(CliError::message("stopped; the next run goes on from here"));
    }
    Ok(last)
}

pub(crate) fn updated_reader(location: &Location) -> Result<IndexReader> {
    match IndexWriter::open(&location.index, &location.root) {
        Ok(mut writer) => {
            if let Some(progress) = index(&mut writer, &location.root)?
                && progress.postponed > 0
            {
                output::note(format!(
                    "{} chat(s) are being written to and may lack their newest messages",
                    progress.postponed
                ));
            }
        }
        Err(KnowledgeError::Busy) => {
            output::note("another homedeck is updating the index; searching what is there");
        }
        Err(error) => return Err(error.into()),
    }
    Ok(IndexReader::open(&location.index)?)
}

#[derive(Serialize)]
struct HitPayload<'a> {
    chat_id: i64,
    chat: &'a str,
    msg_id: i64,
    date: String,
    text: &'a str,
    edited: bool,
    deleted: bool,
    reply_to: Option<i64>,
    media: Option<&'a str>,
    link: Option<&'a str>,
}

#[derive(Serialize)]
struct SearchPayload<'a> {
    total: u64,
    total_is_exact: bool,
    searched_only_newest: Option<u64>,
    periods: &'a [String],
    hits: Vec<HitPayload<'a>>,
}

impl<'a> SearchPayload<'a> {
    fn new(page: &'a SearchPage) -> Self {
        Self {
            total: page.total,
            total_is_exact: page.total_is_exact,
            searched_only_newest: page.searched_only_newest,
            periods: &page.periods,
            hits: page
                .hits
                .iter()
                .map(|hit| HitPayload {
                    chat_id: hit.chat_id,
                    chat: &hit.chat_title,
                    msg_id: hit.msg_id,
                    date: hit.date.format_z(),
                    text: &hit.text,
                    edited: hit.edited,
                    deleted: hit.deleted,
                    reply_to: hit.reply_to,
                    media: hit.media_type.as_deref(),
                    link: hit.link.as_deref(),
                })
                .collect(),
        }
    }
}

fn search(args: &KnowledgeSearchArgs, format: Format) -> Result<Outcome> {
    let zone = match &args.zone {
        None => PeriodContext::in_system_zone(now()),
        Some(name) => PeriodContext::in_zone(now(), name)
            .ok_or_else(|| CliError::message(format!("there is no time zone named {name}")))?,
    };
    let request = SearchRequest {
        text: &args.query,
        chat: args.chat.as_deref(),
        period: args.period.as_deref(),
        sort: match args.sort {
            SortArg::Newest => Sort::Newest,
            SortArg::Oldest => Sort::Oldest,
            SortArg::Relevance => Sort::Relevance,
        },
        limit: args.limit,
        offset: args.offset,
    };
    let page = updated_reader(&locate(&args.archive)?)?.search(&request, &zone)?;
    if format.is_json() {
        output::emit_json("knowledge_search", SearchPayload::new(&page))?;
        return Ok(Outcome::Success);
    }
    for period in &page.periods {
        output::line(format!("Period: {period}"));
    }
    for hit in &page.hits {
        output::line(format!(
            "{}  {}  #{}{}",
            hit.date,
            printable(&hit.chat_title),
            hit.msg_id,
            marks(hit.edited, hit.deleted)
        ));
        output::line(format!("    {}", printable(&hit.text)));
        if let Some(link) = &hit.link {
            output::line(format!("    {}", printable(link)));
        }
    }
    output::line(format!(
        "Shown {} of {}{}.",
        page.hits.len(),
        if page.total_is_exact {
            ""
        } else {
            "more than "
        },
        page.total
    ));
    if let Some(rows) = page.searched_only_newest {
        output::line(format!(
            "A text of one or two letters is looked for in the newest {rows} messages only."
        ));
    }
    Ok(Outcome::Success)
}

fn marks(edited: bool, deleted: bool) -> &'static str {
    match (edited, deleted) {
        (false, false) => "",
        (true, false) => "  (edited)",
        (false, true) => "  (deleted)",
        (true, true) => "  (edited, deleted)",
    }
}

/// One line without control characters: a message is written by a stranger, and an escape
/// sequence in it must not reach the terminal.
fn printable(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Serialize)]
struct ContextMessagePayload<'a> {
    msg_id: i64,
    date: String,
    text: &'a str,
    edited: bool,
    deleted: bool,
    reply_to: Option<i64>,
    is_target: bool,
}

#[derive(Serialize)]
struct ContextPayload<'a> {
    chat_id: i64,
    chat: &'a str,
    messages: Vec<ContextMessagePayload<'a>>,
}

impl<'a> ContextPayload<'a> {
    fn new(found: &'a Context) -> Self {
        Self {
            chat_id: found.chat_id,
            chat: &found.chat_title,
            messages: found
                .messages
                .iter()
                .map(|message| ContextMessagePayload {
                    msg_id: message.msg_id,
                    date: message.date.format_z(),
                    text: &message.text,
                    edited: message.edited,
                    deleted: message.deleted,
                    reply_to: message.reply_to,
                    is_target: message.is_target,
                })
                .collect(),
        }
    }
}

fn context(args: &KnowledgeContextArgs, format: Format) -> Result<Outcome> {
    let found = updated_reader(&locate(&args.archive)?)?
        .context(&args.chat, args.msg_id, args.before, args.after)?
        .ok_or_else(|| CliError::message(format!("the chat has no message {}", args.msg_id)))?;
    if format.is_json() {
        output::emit_json("knowledge_context", ContextPayload::new(&found))?;
        return Ok(Outcome::Success);
    }
    output::line(printable(&found.chat_title));
    for message in &found.messages {
        output::line(format!(
            "{} {}  #{}{}  {}",
            if message.is_target { ">" } else { " " },
            message.date,
            message.msg_id,
            marks(message.edited, message.deleted),
            printable(&message.text)
        ));
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct ReindexPayload {
    archive: String,
    messages: u64,
    postponed_chats: usize,
}

fn reindex(args: &ArchiveArgs, format: Format) -> Result<Outcome> {
    let location = locate(args)?;
    let mut writer = IndexWriter::create(&location.index, &location.root)?;
    let progress = index(&mut writer, &location.root)?;
    let payload = ReindexPayload {
        archive: location.root.display().to_string(),
        messages: progress.map_or(0, |progress| progress.indexed),
        postponed_chats: progress.map_or(0, |progress| progress.postponed),
    };
    if format.is_json() {
        output::emit_json("knowledge_reindex", payload)?;
        return Ok(Outcome::Success);
    }
    output::line(format!(
        "Indexed {} messages of {}.",
        payload.messages, payload.archive
    ));
    if payload.postponed_chats > 0 {
        output::line(format!(
            "{} chat(s) could not be read now; the next search tries them again.",
            payload.postponed_chats
        ));
    }
    Ok(Outcome::Success)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use homedeck_chats::archive_settings::{self, ArchiveSettings, demo_root};

    use homedeck_knowledge::index::{index_path_for, live_index_path};

    use super::{locate_in, printable};

    fn folder(path: &Path) {
        std::fs::create_dir_all(path).expect("create");
    }

    #[test]
    fn without_archive_the_chosen_folder_is_used_and_the_index_is_the_live_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (settings, data, chosen) = (
            dir.path().join("settings"),
            dir.path().join("data"),
            dir.path().join("chosen"),
        );
        folder(&chosen);
        archive_settings::save(
            &settings,
            &ArchiveSettings {
                archive_root: Some(chosen.clone()),
                use_demo: false,
            },
        )
        .expect("save");
        let found = locate_in(None, &settings, &data, None).expect("locate");
        assert_eq!(found.root, chosen);
        assert_eq!(found.index, live_index_path(&data));
    }

    #[test]
    fn the_demo_setting_points_at_the_demo_archive_with_an_index_of_its_own() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (settings, data) = (dir.path().join("settings"), dir.path().join("data"));
        archive_settings::save(
            &settings,
            &ArchiveSettings {
                archive_root: None,
                use_demo: true,
            },
        )
        .expect("save");
        let missing = locate_in(None, &settings, &data, None).expect_err("not made yet");
        assert!(missing.to_string().contains("demo archive"), "{missing}");
        folder(&demo_root(&data));
        let found = locate_in(None, &settings, &data, None).expect("locate");
        assert_eq!(found.root, demo_root(&data));
        assert_eq!(found.index, index_path_for(&data, &found.root));
        assert_ne!(found.index, live_index_path(&data));
    }

    #[test]
    fn the_archive_option_beats_the_settings_and_a_broken_settings_file_is_reported() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (settings, data, named) = (
            dir.path().join("settings"),
            dir.path().join("data"),
            dir.path().join("named"),
        );
        folder(&named);
        folder(&settings);
        std::fs::write(archive_settings::settings_path(&settings), "{broken").expect("write");
        let found = locate_in(Some(&named), &settings, &data, None).expect("locate");
        assert!(found.root.ends_with("named"));
        let error = locate_in(None, &settings, &data, Some(dir.path())).expect_err("broken");
        assert!(error.to_string().contains("telegram.json"), "{error}");
    }

    #[test]
    fn with_nothing_chosen_the_desktop_default_is_used_or_explained() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (settings, data, desktop) = (
            dir.path().join("settings"),
            dir.path().join("data"),
            dir.path().join("desktop"),
        );
        folder(&desktop);
        let error = locate_in(None, &settings, &data, Some(&desktop)).expect_err("no archive");
        assert!(error.to_string().contains("--archive"), "{error}");
        folder(&desktop.join("ChatImport"));
        let found = locate_in(None, &settings, &data, Some(&desktop)).expect("locate");
        assert_eq!(found.root, desktop.join("ChatImport"));
        let none = locate_in(None, &settings, &data, None).expect_err("no desktop");
        assert!(none.to_string().contains("Desktop"), "{none}");
    }

    #[test]
    fn an_escape_sequence_in_a_message_never_reaches_the_terminal() {
        assert_eq!(printable("a\u{1b}[2Jb\r\nc\u{9b}d"), "a [2Jb c d");
    }
}
