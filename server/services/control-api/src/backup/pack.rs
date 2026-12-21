//! Cutting a backup into volumes. A volume is an ordinary zip; pieces are added one after
//! another and a new volume starts when the next piece would not fit, so no piece is ever cut
//! and every volume opens alone. The size of a volume is bounded before it is written (the
//! [`Budget`]) and checked after, so the limit is a guarantee and not a hope.

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use super::error::BackupError;
use super::manifest::{Kind, Piece, VOLUME_FILE, VolumeEntry, VolumeJson};

const COPY_BUFFER: usize = 256 * 1024;
const FIXED: u64 = 1024;
const ENTRY_HEADERS: u64 = 30 + 46 + 24;
const RESERVE: u64 = 64 * 1024;

/// The largest piece that always fits an empty volume.
pub(crate) fn piece_cap(limit: u64) -> u64 {
    limit.saturating_sub(RESERVE)
}

fn stored_bound(size: u64, compress: bool) -> u64 {
    if compress {
        size.saturating_add(size / 1000).saturating_add(64)
    } else {
        size
    }
}

/// What one more piece costs a volume, at most.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cost {
    entry: u64,
    json: u64,
}

impl Cost {
    pub(crate) fn of(piece: &Piece, size: u64, compress: bool) -> Self {
        let name = u64::try_from(piece.name.len()).unwrap_or(u64::MAX);
        let json = serde_json::to_vec(piece).map_or(u64::MAX / 8, |bytes| bytes.len() as u64 + 25);
        Self {
            entry: ENTRY_HEADERS
                .saturating_add(name.saturating_mul(2))
                .saturating_add(stored_bound(size, compress)),
            json,
        }
    }
}

/// The running upper bound of one volume's size.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Budget {
    limit: u64,
    entries: u64,
    json: u64,
    count: usize,
}

impl Budget {
    pub(crate) fn new(limit: u64) -> Self {
        Self {
            limit,
            entries: 0,
            json: 0,
            count: 0,
        }
    }

    fn total(&self, entries: u64, json: u64) -> u64 {
        FIXED
            .saturating_add(entries)
            .saturating_add(stored_bound(json, true))
            .saturating_add(ENTRY_HEADERS + 2 * VOLUME_FILE.len() as u64)
    }

    pub(crate) fn fits(&self, cost: Cost) -> bool {
        self.total(
            self.entries.saturating_add(cost.entry),
            self.json.saturating_add(cost.json),
        ) <= self.limit
    }

    pub(crate) fn add(&mut self, cost: Cost) {
        self.entries = self.entries.saturating_add(cost.entry);
        self.json = self.json.saturating_add(cost.json);
        self.count += 1;
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0
    }
}

/// A piece waiting in a file: the writer fills its size and hash.
#[derive(Debug)]
pub(crate) struct PieceFile {
    pub(crate) path: PathBuf,
    pub(crate) compress: bool,
    pub(crate) piece: Piece,
}

struct OpenVolume {
    number: u32,
    partial: PathBuf,
    final_path: PathBuf,
    zip: ZipWriter<BufWriter<File>>,
    budget: Budget,
    pieces: Vec<Piece>,
}

struct State {
    directory: PathBuf,
    kind: Kind,
    id: String,
    limit: u64,
    cancel: CancellationToken,
    open: Option<OpenVolume>,
    done: Vec<VolumeEntry>,
}

pub(crate) struct VolumeWriter {
    state: Option<State>,
}

impl VolumeWriter {
    pub(crate) fn new(
        directory: PathBuf,
        kind: Kind,
        id: String,
        limit: u64,
        cancel: CancellationToken,
    ) -> Self {
        Self {
            state: Some(State {
                directory,
                kind,
                id,
                limit,
                cancel,
                open: None,
                done: Vec::new(),
            }),
        }
    }

    /// Adds the file as a piece of the current volume, or of a new one when it does not fit,
    /// then deletes the file. The piece comes back with its size and SHA-256.
    pub(crate) async fn add(&mut self, file: PieceFile) -> Result<Piece, BackupError> {
        let mut state = self.take()?;
        let (state, result) = tokio::task::spawn_blocking(move || {
            let result = state.add(file);
            (state, result)
        })
        .await?;
        self.state = Some(state);
        result
    }

    pub(crate) async fn finish(mut self) -> Result<Vec<VolumeEntry>, BackupError> {
        let mut state = self.take()?;
        tokio::task::spawn_blocking(move || {
            state.close()?;
            Ok(state.done)
        })
        .await?
    }

    fn take(&mut self) -> Result<State, BackupError> {
        self.state
            .take()
            .ok_or_else(|| BackupError::Task("the volume writer was lost".to_string()))
    }
}

impl State {
    fn add(&mut self, file: PieceFile) -> Result<Piece, BackupError> {
        let PieceFile {
            path,
            compress,
            mut piece,
        } = file;
        let size = std::fs::metadata(&path)?.len();
        let cost = Cost::of(&piece, size, compress);
        if !self.open.as_ref().is_none_or(|open| open.budget.fits(cost)) {
            self.close()?;
        }
        if self.open.is_none() {
            self.open_next()?;
        }
        let Some(open) = self.open.as_mut() else {
            return Err(BackupError::Task("no open volume".to_string()));
        };
        if open.budget.is_empty() && !open.budget.fits(cost) {
            return Err(BackupError::PieceTooLarge(piece.name));
        }
        let method = if compress {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        };
        let mut options = SimpleFileOptions::default().compression_method(method);
        if compress {
            options = options.compression_level(Some(6));
        }
        open.zip.start_file(piece.name.as_str(), options)?;
        let mut input = File::open(&path)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; COPY_BUFFER];
        let mut copied = 0u64;
        loop {
            if self.cancel.is_cancelled() {
                return Err(BackupError::Cancelled);
            }
            let read = input.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            open.zip.write_all(&buffer[..read])?;
            copied += read as u64;
        }
        piece.bytes = copied;
        piece.sha256 = format!("{:x}", hasher.finalize());
        open.budget.add(Cost::of(&piece, copied, compress));
        open.pieces.push(piece.clone());
        drop(input);
        std::fs::remove_file(&path)?;
        Ok(piece)
    }

    fn open_next(&mut self) -> Result<(), BackupError> {
        let number = u32::try_from(self.done.len())
            .unwrap_or(u32::MAX)
            .saturating_add(1);
        let name = format!("{}-{}-{number:03}.zip", self.kind.file_prefix(), self.id);
        let final_path = self.directory.join(&name);
        let partial = self.directory.join(format!("{name}.partial"));
        let file = File::create(&partial)?;
        self.open = Some(OpenVolume {
            number,
            partial,
            final_path,
            zip: ZipWriter::new(BufWriter::with_capacity(1 << 20, file)),
            budget: Budget::new(self.limit),
            pieces: Vec::new(),
        });
        Ok(())
    }

    fn close(&mut self) -> Result<(), BackupError> {
        let Some(mut open) = self.open.take() else {
            return Ok(());
        };
        let described = VolumeJson {
            backup_id: self.id.clone(),
            volume: open.number,
            kind: self.kind,
            pieces: open.pieces.clone(),
        };
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        open.zip.start_file(VOLUME_FILE, options)?;
        open.zip
            .write_all(&serde_json::to_vec_pretty(&described).map_err(std::io::Error::other)?)?;
        let mut writer = open.zip.finish()?;
        writer.flush()?;
        let file = writer.into_inner().map_err(|error| error.into_error())?;
        file.sync_all()?;
        drop(file);
        let bytes = std::fs::metadata(&open.partial)?.len();
        if bytes > self.limit {
            return Err(BackupError::Inconsistent(format!(
                "volume {} came out at {bytes} bytes, above the limit of {}",
                open.number, self.limit
            )));
        }
        let sha256 = hash_file(&open.partial, &self.cancel)?;
        std::fs::rename(&open.partial, &open.final_path)?;
        let file = open
            .final_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.done.push(VolumeEntry {
            number: open.number,
            file,
            bytes,
            sha256,
            pieces: open.pieces,
        });
        Ok(())
    }
}

pub(crate) fn hash_file(path: &Path, cancel: &CancellationToken) -> Result<String, BackupError> {
    let mut input = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; COPY_BUFFER];
    loop {
        if cancel.is_cancelled() {
            return Err(BackupError::Cancelled);
        }
        let read = input.read(&mut buffer)?;
        if read == 0 {
            return Ok(format!("{:x}", hasher.finalize()));
        }
        hasher.update(&buffer[..read]);
    }
}

#[cfg(test)]
mod tests;
