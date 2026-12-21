//! The copy of every digest in `exports/digests/` (spec 6.11.11).

use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::state::AppState;
use crate::storage::roots;

/// Writes `YYYY-MM-DD_<id><suffix>.md` atomically. A failure is logged and returned; the
/// caller does not undo the decision it records.
pub(crate) async fn write_copy(
    state: &AppState,
    digest_id: i64,
    content_md: &str,
    suffix: &str,
) -> std::io::Result<PathBuf> {
    let directory = roots::exports_write_dir(state)
        .await
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    tokio::fs::create_dir_all(&directory).await?;
    let date = Timestamp::now()
        .to_zoned(state.zone.clone())
        .strftime("%Y-%m-%d")
        .to_string();
    let name = format!("{date}_{digest_id}{suffix}.md");
    write_atomic(&directory, &name, content_md).await
}

/// Writes `content` to `directory/name` through a temporary file in the same folder, so a
/// reader never sees half of it.
pub(crate) async fn write_atomic(
    directory: &Path,
    name: &str,
    content: &str,
) -> std::io::Result<PathBuf> {
    let target = directory.join(name);
    let partial = directory.join(format!(".{name}.partial"));
    tokio::fs::write(&partial, content.as_bytes()).await?;
    tokio::fs::rename(&partial, &target).await?;
    Ok(target)
}

pub(crate) async fn write_copy_logged(
    state: &AppState,
    digest_id: i64,
    content_md: Option<&str>,
    suffix: &str,
) {
    let Some(content) = content_md else {
        return;
    };
    if let Err(error) = write_copy(state, digest_id, content, suffix).await {
        tracing::warn!(digest_id, %error, "could not write the digest's export copy");
    }
}
