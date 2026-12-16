//! Bringing the indexes up to date: the live archive's, and, with it, what is mounted.

use std::path::Path;

use homedeck_chats::UtcSeconds;
use homedeck_core::{AppPaths, CancellationToken};
use homedeck_knowledge::KnowledgeError;
use homedeck_knowledge::index::{IndexBuilder, IndexReader, IndexWriter, Progress};
use homedeck_knowledge::packs::{OverEverything, toolbox_over_everything};
use homedeck_knowledge::topics::TopicSet;

use super::locate::Location;
use crate::error::{CliError, Result};
use crate::output;

/// Steps between two progress lines of a long build.
const REPORT_EVERY: usize = 25;

pub(crate) fn now() -> UtcSeconds {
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

pub(crate) fn index(writer: &mut IndexWriter, root: &Path) -> Result<Option<Progress>> {
    let cancel = crate::commands::interrupt::cancelled_by_signals();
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

fn updated_reader(location: &Location) -> Result<IndexReader> {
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

/// The one way a command opens what it searches: the live index brought up to date, every
/// mounted pack's index refreshed, and the notes file, as a toolbox and as merged search
/// sources. A pack that cannot be searched is reported and left out. The search and the
/// context commands, the assistant and the MCP tools all open it through here.
pub(crate) fn open_everything(location: &Location) -> Result<OverEverything> {
    drop(updated_reader(location)?);
    let paths = AppPaths::resolve().map_err(CliError::from)?;
    let cancel = crate::commands::interrupt::cancelled_by_signals();
    let everything = toolbox_over_everything(
        &location.index,
        paths.settings_dir(),
        paths.data_dir(),
        now(),
        &cancel,
    )?;
    for pack in &everything.skipped {
        output::note(format!(
            "warning: the pack {} is not searched: {}",
            pack.id, pack.reason
        ));
    }
    Ok(everything)
}
