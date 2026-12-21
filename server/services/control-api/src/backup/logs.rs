//! The log archive: every container's lines since the last archive, as `<service>/<from>_<to>.jsonl`
//! files in volumes of the same format as a database backup. The watermark lives in the
//! database and moves only once the archive is complete, so a failed run is simply run again
//! over the same window. The `finished` lines of the window are added up into the daily figures
//! (`reports::figures`) in memory and stored in the same transaction as the watermark, so a
//! window is counted exactly once.

use std::path::PathBuf;

use jiff::Timestamp;
use server_common::logging::{note, observe, skipped};
use server_common::process;
use server_db::settings::{self, keys};
use tokio::io::{AsyncWriteExt, BufWriter};

use self::lines::{LineSplitter, range_name, record, split_timestamp};
use super::error::BackupError;
use super::manifest::{self, FORMAT, Kind, Manifest, Piece, PieceKind};
use super::pack::{PieceFile, VolumeWriter, piece_cap};
use super::retention::{self, PARTIAL_SUFFIX, PartialGuard};
use crate::docker::{self, LOG_SERVICES};
use crate::reports::figures::FigureBook;
use crate::reports::store as figures;
use crate::state::AppState;
use crate::storage::roots;

mod lines;

const CHUNK_MAX: u64 = 256 * 1024 * 1024;

pub(crate) enum LogOutcome {
    Skipped(String),
    Archived {
        manifest: Box<Manifest>,
        folder: PathBuf,
        kept: usize,
    },
}

pub(crate) async fn archive(state: &AppState) -> Result<LogOutcome, BackupError> {
    observe(process!("control.log_archive"), run(state)).await
}

async fn run(state: &AppState) -> Result<LogOutcome, BackupError> {
    if !state.docker.enabled {
        skipped();
        return Ok(LogOutcome::Skipped(
            "no Docker proxy is configured".to_string(),
        ));
    }
    let started_at = Timestamp::now();
    let cut = Timestamp::from_second(started_at.as_second()).unwrap_or(started_at);
    let since: Option<Timestamp> = settings::get(&state.pool, keys::LOG_ARCHIVE_UNTIL)
        .await
        .map_err(|error| BackupError::Task(error.to_string()))?;
    if since.is_some_and(|since| since >= cut) {
        skipped();
        return Ok(LogOutcome::Skipped(
            "nothing new since the last archive".to_string(),
        ));
    }

    let limit = state.config.backup.max_volume_bytes;
    let root = roots::backup_write_root(state, Kind::Logs.directory()).await?;
    tokio::fs::create_dir_all(&root).await?;
    retention::clear_partial(&root).await?;
    let id = retention::fresh_stamp(&root, started_at);
    let work = root.join(format!("{id}{PARTIAL_SUFFIX}"));
    let temp = work.join("tmp");
    tokio::fs::create_dir_all(&temp).await?;
    let guard = PartialGuard::new(work.clone());

    let mut collector = Collector {
        state,
        writer: VolumeWriter::new(
            work.clone(),
            Kind::Logs,
            id.clone(),
            limit,
            state.cancel.clone(),
        ),
        temp: temp.clone(),
        chunk_cap: piece_cap(limit).min(CHUNK_MAX),
        counter: 0,
        used_names: std::collections::HashSet::new(),
        files: 0,
        lines: 0,
        book: FigureBook::default(),
    };
    for service in LOG_SERVICES {
        collector.service(service, since, cut).await?;
    }
    let Collector {
        writer,
        files,
        lines,
        book,
        ..
    } = collector;
    let volumes = writer.finish().await?;
    tokio::fs::remove_dir_all(&temp).await?;

    if files == 0 {
        drop(guard);
        move_watermark(state, &book, cut).await?;
        skipped();
        return Ok(LogOutcome::Skipped(
            "the containers wrote nothing new".to_string(),
        ));
    }
    let manifest = Manifest {
        format: FORMAT,
        kind: Kind::Logs,
        id: id.clone(),
        server_version: env!("CARGO_PKG_VERSION").to_string(),
        postgres_version: None,
        schema_version: None,
        started_at,
        finished_at: Timestamp::now(),
        max_volume_bytes: limit,
        covers_from: since,
        covers_to: Some(cut),
        tables: Vec::new(),
        volumes,
    };
    manifest::write(&work, &manifest).await?;
    let folder = root.join(&id);
    tokio::fs::rename(&work, &folder).await?;
    guard.keep();
    move_watermark(state, &book, cut).await?;
    let kept = retention::prune(&root, state.config.log_archives_kept()).await?;
    note("volumes", manifest.volumes.len());
    note("files", files);
    note("lines", lines);
    note("figures", book.len());
    note("bytes", manifest.bytes());
    Ok(LogOutcome::Archived {
        manifest: Box::new(manifest),
        folder,
        kept,
    })
}

async fn move_watermark(
    state: &AppState,
    book: &FigureBook,
    cut: Timestamp,
) -> Result<(), BackupError> {
    figures::commit_window(&state.pool, book, cut)
        .await
        .map_err(|error| BackupError::Task(error.to_string()))
}

struct Collector<'a> {
    state: &'a AppState,
    writer: VolumeWriter,
    temp: PathBuf,
    chunk_cap: u64,
    counter: u32,
    used_names: std::collections::HashSet<String>,
    files: usize,
    lines: u64,
    book: FigureBook,
}

struct Chunk {
    path: PathBuf,
    file: BufWriter<tokio::fs::File>,
    bytes: u64,
    lines: u64,
    first: Timestamp,
    last: Timestamp,
}

impl Collector<'_> {
    async fn service(
        &mut self,
        service: &'static str,
        since: Option<Timestamp>,
        cut: Timestamp,
    ) -> Result<(), BackupError> {
        let span = process!(debug, "control.log_archive_service", service);
        observe(span, self.read_service(service, since, cut)).await
    }

    async fn read_service(
        &mut self,
        service: &'static str,
        since: Option<Timestamp>,
        cut: Timestamp,
    ) -> Result<(), BackupError> {
        let state = self.state;
        let Some(mut response) = docker::log_stream(
            state,
            service,
            since.map(|since| since.as_second()),
            cut.as_second(),
        )
        .await
        .map_err(|failure| BackupError::Docker(failure.to_string()))?
        else {
            skipped();
            return Ok(());
        };
        let mut splitter = LineSplitter::default();
        let mut chunk: Option<Chunk> = None;
        let mut batch = Vec::new();
        loop {
            let piece = response
                .chunk()
                .await
                .map_err(|error| BackupError::Docker(error.to_string()))?;
            match &piece {
                Some(bytes) => splitter.feed(bytes, &mut batch),
                None => splitter.finish(&mut batch),
            }
            for line in batch.drain(..) {
                self.line(service, &mut chunk, &line, since, cut).await?;
            }
            if state.cancel.is_cancelled() {
                return Err(BackupError::Cancelled);
            }
            if piece.is_none() {
                break;
            }
        }
        self.flush(service, chunk.take()).await
    }

    async fn line(
        &mut self,
        service: &'static str,
        chunk: &mut Option<Chunk>,
        line: &[u8],
        since: Option<Timestamp>,
        cut: Timestamp,
    ) -> Result<(), BackupError> {
        let Some((at, text)) = split_timestamp(line) else {
            return Ok(());
        };
        if since.is_some_and(|since| at < since) || at >= cut {
            return Ok(());
        }
        self.book.add_line(service, at, text);
        let bytes = record(at, text);
        let size = bytes.len() as u64;
        if chunk
            .as_ref()
            .is_some_and(|open| open.bytes + size > self.chunk_cap)
        {
            self.flush(service, chunk.take()).await?;
        }
        if chunk.is_none() {
            self.counter += 1;
            let path = self.temp.join(format!("{:05}.lines", self.counter));
            let file = BufWriter::new(tokio::fs::File::create(&path).await?);
            *chunk = Some(Chunk {
                path,
                file,
                bytes: 0,
                lines: 0,
                first: at,
                last: at,
            });
        }
        if let Some(open) = chunk.as_mut() {
            open.file.write_all(&bytes).await?;
            open.bytes += size;
            open.lines += 1;
            open.last = at;
        }
        Ok(())
    }

    async fn flush(&mut self, service: &str, chunk: Option<Chunk>) -> Result<(), BackupError> {
        let Some(mut chunk) = chunk else {
            return Ok(());
        };
        chunk.file.flush().await?;
        drop(chunk.file);
        let mut name = format!("{service}/{}.jsonl", range_name(chunk.first, chunk.last));
        let mut suffix = 1;
        while !self.used_names.insert(name.clone()) {
            suffix += 1;
            name = format!(
                "{service}/{}-{suffix}.jsonl",
                range_name(chunk.first, chunk.last)
            );
        }
        let piece = Piece {
            rows: Some(chunk.lines),
            service: Some(service.to_string()),
            from: Some(chunk.first),
            to: Some(chunk.last),
            ..Piece::new(name, PieceKind::Log)
        };
        let added = self
            .writer
            .add(PieceFile {
                path: chunk.path,
                compress: true,
                piece,
            })
            .await?;
        self.files += 1;
        self.lines += chunk.lines;
        note("bytes", added.bytes);
        Ok(())
    }
}
