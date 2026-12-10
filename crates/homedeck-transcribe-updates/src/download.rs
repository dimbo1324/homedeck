use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use homedeck_core::CancellationToken;
use sha2::{Digest, Sha256};

use crate::UpdateError;
use crate::net::{Fetcher, backoff, is_transient, open_download};
use crate::util::{feed_file, hex, path_io};

const CHUNK: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
/// Attempts at one download, each resuming from what the earlier ones wrote, as the
/// standalone tool's notes did with `curl --retry 10 -C -` against Hugging Face.
const DOWNLOAD_ATTEMPTS: u32 = 10;

pub(crate) struct DownloadSpec<'a> {
    pub item: &'a str,
    pub url: &'a str,
    pub part: &'a Path,
    /// Lowercase hex.
    pub expected_sha256: &'a str,
    pub expected_size: Option<u64>,
}

/// Downloads into `spec.part`, hashing as it streams, and leaves the file there only when
/// its SHA-256 is the expected one. An existing part is resumed when the server answers
/// `206`; a `200` starts over. Cancellation and a dropped connection leave the part for a
/// later resume; a mismatch deletes it.
pub(crate) fn download_verified(
    fetcher: &dyn Fetcher,
    spec: &DownloadSpec<'_>,
    cancel: &CancellationToken,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), UpdateError> {
    if let Some(parent) = spec.part.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|source| path_io("cannot create", parent, source))?;
    }
    let mut existing = std::fs::metadata(spec.part).map_or(0, |meta| meta.len());
    if spec.expected_size.is_some_and(|size| existing > size) {
        remove_part(spec.part);
        existing = 0;
    }

    let mut hasher = Sha256::new();
    if existing > 0 && spec.expected_size == Some(existing) {
        feed_file(spec.part, &mut hasher, cancel)?;
        progress(existing, Some(existing));
        return verify(spec, hasher);
    }
    let mut attempt = 1;
    loop {
        hasher = Sha256::new();
        match stream(fetcher, spec, existing, &mut hasher, cancel, progress) {
            Ok(()) => break,
            Err(error) if is_transient(&error) && attempt < DOWNLOAD_ATTEMPTS => {
                pause(backoff(attempt), cancel)?;
                attempt += 1;
                existing = std::fs::metadata(spec.part).map_or(0, |meta| meta.len());
            }
            Err(error) => return Err(error),
        }
    }
    verify(spec, hasher)
}

/// Waits out a retry pause in short steps, so a cancel is not held up by it.
fn pause(total: Duration, cancel: &CancellationToken) -> Result<(), UpdateError> {
    let until = Instant::now() + total;
    while Instant::now() < until {
        if cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(100).min(total));
    }
    Ok(())
}

fn stream(
    fetcher: &dyn Fetcher,
    spec: &DownloadSpec<'_>,
    mut existing: u64,
    hasher: &mut Sha256,
    cancel: &CancellationToken,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), UpdateError> {
    let opened = if existing > 0 {
        match open_download(fetcher, spec.url, existing) {
            Err(UpdateError::HttpStatus { status: 416, .. }) => {
                remove_part(spec.part);
                existing = 0;
                open_download(fetcher, spec.url, 0)?
            }
            other => other?,
        }
    } else {
        open_download(fetcher, spec.url, 0)?
    };

    let resume = existing > 0
        && opened.status == 206
        && opened.range_start.is_none_or(|start| start == existing);
    if opened.status == 206 && !resume {
        return Err(UpdateError::Network {
            url: spec.url.to_string(),
            reason: "the server answered a range that was not asked for".to_string(),
        });
    }

    let mut file = if resume {
        feed_file(spec.part, hasher, cancel)?;
        std::fs::OpenOptions::new()
            .append(true)
            .open(spec.part)
            .map_err(|source| path_io("cannot open", spec.part, source))?
    } else {
        *hasher = Sha256::new();
        existing = 0;
        std::fs::File::create(spec.part)
            .map_err(|source| path_io("cannot create", spec.part, source))?
    };

    let total = opened
        .content_length
        .map(|length| length + existing)
        .or(spec.expected_size);
    let mut done = existing;
    let mut received = 0u64;
    let mut reader = opened.reader;
    let mut buffer = vec![0u8; CHUNK];
    let mut last_report = Instant::now();
    progress(done, total);
    loop {
        if cancel.is_cancelled() {
            let _ = file.flush();
            return Err(UpdateError::Cancelled);
        }
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                let _ = file.flush();
                return Err(UpdateError::Network {
                    url: spec.url.to_string(),
                    reason: error.to_string(),
                });
            }
        };
        file.write_all(&buffer[..read])
            .map_err(|source| path_io("cannot write", spec.part, source))?;
        hasher.update(&buffer[..read]);
        done += read as u64;
        received += read as u64;
        // A server sending more than it announced (or than the check found) is not read to
        // its end: what was written cannot match the expected hash, so `verify` removes it,
        // and the disk never holds more than the file and one chunk.
        if total.is_some_and(|limit| done > limit) {
            break;
        }
        if last_report.elapsed() >= PROGRESS_INTERVAL {
            progress(done, total);
            last_report = Instant::now();
        }
    }
    file.flush()
        .map_err(|source| path_io("cannot write", spec.part, source))?;
    progress(done, total);

    if opened
        .content_length
        .is_some_and(|length| received < length)
    {
        return Err(UpdateError::Network {
            url: spec.url.to_string(),
            reason: "the connection closed before the whole file arrived".to_string(),
        });
    }
    Ok(())
}

fn verify(spec: &DownloadSpec<'_>, hasher: Sha256) -> Result<(), UpdateError> {
    let actual = hex(&hasher.finalize());
    if actual.eq_ignore_ascii_case(spec.expected_sha256) {
        return Ok(());
    }
    remove_part(spec.part);
    Err(UpdateError::ChecksumMismatch {
        item: spec.item.to_string(),
        expected: spec.expected_sha256.to_ascii_lowercase(),
        actual,
    })
}

fn remove_part(part: &Path) {
    let _ = std::fs::remove_file(part);
}
