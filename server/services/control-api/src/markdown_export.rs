//! The Markdown copy for Obsidian (Q73 item 16): digests that were approved or published, the
//! answers the owner rated with a thumb up, and the kept reports, as notes under
//! `exports/obsidian/{digests,answers,reports}/`. A name is the date plus the id, so a second
//! run rewrites the same file; a file whose bytes would not change is left alone.

mod entries;
mod front;
mod sources;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use server_common::api::MarkdownExportResult;
use server_common::logging::{note, observe};
use server_common::process;
use server_db::{DbError, Result};

use crate::digests::export::write_atomic;
use crate::state::AppState;
use crate::storage::roots;
use entries::Entry;

pub(crate) async fn run(state: &AppState) -> Result<MarkdownExportResult> {
    let span = process!("control.markdown_export");
    observe(span, async {
        let chats = entries::chats(&state.pool).await?;
        let mut all = entries::digests(&state.pool, &state.zone, &chats).await?;
        all.extend(entries::answers(&state.pool, &state.zone, &chats).await?);
        all.extend(entries::reports(&state.pool, &state.zone).await?);
        let (write, read) = roots::obsidian_dirs(state)
            .await
            .map_err(|error| DbError::Invalid(error.to_string()))?;
        let result = write_all(&write, &read, all).await;
        note("written", result.written);
        note("unchanged", result.unchanged);
        note("failed", result.failed);
        Ok(result)
    })
    .await
}

pub(crate) fn summary(result: &MarkdownExportResult) -> String {
    format!(
        "{} notes written, {} unchanged, {} failed",
        result.written, result.unchanged, result.failed
    )
}

async fn write_all(root: &Path, read: &[PathBuf], all: Vec<Entry>) -> MarkdownExportResult {
    let mut result = MarkdownExportResult::default();
    for entry in all {
        match write_one(root, read, &entry).await {
            Ok(true) => result.written += 1,
            Ok(false) => result.unchanged += 1,
            Err(error) => {
                result.failed += 1;
                tracing::warn!(folder = entry.folder, name = %entry.name, %error, "could not write a note");
            }
        }
    }
    result
}

async fn holds(file: &Path, content: &str) -> bool {
    tokio::fs::read(file)
        .await
        .is_ok_and(|existing| existing == content.as_bytes())
}

async fn write_one(root: &Path, read: &[PathBuf], entry: &Entry) -> std::io::Result<bool> {
    let directory = root.join(entry.folder);
    for other in read.iter().filter(|other| other.as_path() != root) {
        if holds(&other.join(entry.folder).join(&entry.name), &entry.content).await {
            return Ok(false);
        }
    }
    if holds(&directory.join(&entry.name), &entry.content).await {
        return Ok(false);
    }
    tokio::fs::create_dir_all(&directory).await?;
    write_atomic(&directory, &entry.name, &entry.content).await?;
    Ok(true)
}
