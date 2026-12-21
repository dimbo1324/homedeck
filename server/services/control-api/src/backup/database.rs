//! The database backup: pieces of one snapshot, packed into volumes.
//!
//! The pieces, in the order a restore needs them: the schema before data; the data of every
//! table, one `pg_dump -Fc` file each (a monthly partition of `messages` is a table of its own,
//! so each month is a piece); the sequences' values; the schema after data (indexes,
//! constraints). A table too large to be one piece is read as `COPY` text by ranges of heap
//! blocks instead, each range a complete piece that loads on its own.

use std::path::{Path, PathBuf};

use jiff::Timestamp;
use server_common::logging::{note, observe};
use server_common::process;

use super::error::BackupError;
use super::manifest::{self, FORMAT, Kind, Manifest, Piece, PieceKind, TableRows};
use super::pack::{PieceFile, VolumeWriter, piece_cap};
use super::pgtools::Selection;
use super::retention::{self, PARTIAL_SUFFIX, PartialGuard};
use super::snapshot::{BLOCK_BYTES, BlockRange, CopyOutcome, Snapshot, TableInfo, quote};
use crate::diskinfo;
use crate::state::AppState;
use crate::storage::roots;

pub(crate) struct Finished {
    pub(crate) manifest: Manifest,
    pub(crate) folder: PathBuf,
}

struct Job<'a> {
    state: &'a AppState,
    snapshot: Snapshot,
    writer: VolumeWriter,
    temp: PathBuf,
    cap: u64,
    counter: u32,
}

pub(crate) async fn run(state: &AppState) -> Result<Finished, BackupError> {
    let started_at = Timestamp::now();
    let limit = state.config.backup.max_volume_bytes;
    let root = roots::backup_write_root(state, Kind::Postgres.directory()).await?;
    tokio::fs::create_dir_all(&root).await?;
    retention::clear_partial(&root).await?;
    let id = retention::fresh_stamp(&root, started_at);
    let work = root.join(format!("{id}{PARTIAL_SUFFIX}"));
    let temp = work.join("tmp");
    tokio::fs::create_dir_all(&temp).await?;
    let guard = PartialGuard::new(work.clone());

    let mut snapshot = Snapshot::open(&state.pool).await?;
    let tables = snapshot.tables().await?;
    check_space(&root, &tables).await?;
    let postgres_version = snapshot.postgres_version().await?;
    let schema_version = snapshot.schema_version().await?;
    let mut job = Job {
        state,
        snapshot,
        writer: VolumeWriter::new(
            work.clone(),
            Kind::Postgres,
            id.clone(),
            limit,
            state.cancel.clone(),
        ),
        temp,
        cap: piece_cap(limit),
        counter: 0,
    };

    job.section("pre-data", "schema/pre-data.dump").await?;
    let mut counts = Vec::with_capacity(tables.len());
    for table in &tables {
        let rows = job.table(table).await?;
        counts.push(TableRows {
            table: table.qualified(),
            rows,
        });
    }
    let sequences = job.snapshot.sequences().await?;
    if !sequences.is_empty() {
        job.dump_piece(
            &Selection::Data(sequences),
            Piece {
                section: Some("data".to_string()),
                ..Piece::new("schema/sequences.dump", PieceKind::PgDump)
            },
        )
        .await?;
    }
    job.section("post-data", "schema/post-data.dump").await?;

    let Job {
        snapshot,
        writer,
        temp,
        ..
    } = job;
    let volumes = writer.finish().await?;
    snapshot.close().await?;
    tokio::fs::remove_dir_all(&temp).await?;
    let manifest = Manifest {
        format: FORMAT,
        kind: Kind::Postgres,
        id: id.clone(),
        server_version: env!("CARGO_PKG_VERSION").to_string(),
        postgres_version: Some(postgres_version),
        schema_version,
        started_at,
        finished_at: Timestamp::now(),
        max_volume_bytes: limit,
        covers_from: None,
        covers_to: None,
        tables: counts,
        volumes,
    };
    manifest::write(&work, &manifest).await?;
    let folder = root.join(&id);
    tokio::fs::rename(&work, &folder).await?;
    guard.keep();
    note("volumes", manifest.volumes.len());
    note("pieces", manifest.piece_count());
    note("bytes", manifest.bytes());
    note(
        "rows",
        manifest.tables.iter().map(|table| table.rows).sum::<u64>(),
    );
    Ok(Finished { manifest, folder })
}

/// Where the platform reports free space, a backup that cannot fit is refused before it
/// starts. The data of the tables bounds the dump from above: pg_dump only compresses it.
async fn check_space(root: &Path, tables: &[TableInfo]) -> Result<(), BackupError> {
    let needed: u64 = tables.iter().map(|table| table.bytes).sum();
    let Some(usage) = diskinfo::usage(root.to_path_buf()).await else {
        return Ok(());
    };
    enough_space(needed, usage.free_bytes)
}

pub(crate) fn enough_space(needed: u64, free: u64) -> Result<(), BackupError> {
    if free < needed {
        return Err(BackupError::NoSpace { needed, free });
    }
    Ok(())
}

impl Job<'_> {
    fn next_temp(&mut self) -> PathBuf {
        self.counter += 1;
        self.temp.join(format!("{:05}.piece", self.counter))
    }

    fn check_cancel(&self) -> Result<(), BackupError> {
        if self.state.cancel.is_cancelled() {
            return Err(BackupError::Cancelled);
        }
        Ok(())
    }

    async fn section(&mut self, section: &'static str, name: &str) -> Result<(), BackupError> {
        let piece = Piece {
            section: Some(section.to_string()),
            ..Piece::new(name, PieceKind::PgDump)
        };
        self.dump_piece(&Selection::Section(section), piece).await?;
        Ok(())
    }

    async fn dump_piece(
        &mut self,
        selection: &Selection,
        piece: Piece,
    ) -> Result<Option<Piece>, BackupError> {
        self.check_cancel()?;
        let path = self.next_temp();
        let span = process!(debug, "control.backup_piece", piece = %piece.name);
        let state = self.state;
        let snapshot = self.snapshot.id().to_string();
        let cap = self.cap;
        let dumped = observe(span, async {
            state
                .pg_tools
                .dump(&state.postgres, &snapshot, selection, &path, &state.cancel)
                .await?;
            let size = tokio::fs::metadata(&path).await?.len();
            note("bytes", size);
            if size > cap && piece.kind == PieceKind::PgDump && piece.table.is_some() {
                tokio::fs::remove_file(&path).await?;
                return Ok::<_, BackupError>(None);
            }
            Ok(Some(size))
        })
        .await?;
        if dumped.is_none() {
            return Ok(None);
        }
        let added = self
            .writer
            .add(PieceFile {
                path,
                compress: false,
                piece,
            })
            .await?;
        Ok(Some(added))
    }

    async fn table(&mut self, table: &TableInfo) -> Result<u64, BackupError> {
        self.check_cancel()?;
        let rows = self.snapshot.count(table).await?;
        if rows == 0 {
            return Ok(0);
        }
        if table.bytes <= self.cap {
            let piece = Piece {
                section: Some("data".to_string()),
                table: Some(table.qualified()),
                rows: Some(rows),
                ..Piece::new(
                    format!("data/{}.dump", table.qualified()),
                    PieceKind::PgDump,
                )
            };
            let selection = Selection::Data(vec![table.quoted()]);
            if self.dump_piece(&selection, piece).await?.is_some() {
                return Ok(rows);
            }
        }
        let copied = self.copy_table(table).await?;
        if copied != rows {
            return Err(BackupError::Inconsistent(format!(
                "table {}: its pieces hold {copied} rows, the snapshot counted {rows}",
                table.qualified()
            )));
        }
        Ok(rows)
    }

    async fn copy_table(&mut self, table: &TableInfo) -> Result<u64, BackupError> {
        let blocks = self.snapshot.blocks(table).await?;
        let columns = self.snapshot.columns(table).await?;
        if columns.is_empty() {
            return Err(BackupError::Inconsistent(format!(
                "table {} has no column to copy",
                table.qualified()
            )));
        }
        let load = format!(
            "COPY {} ({}) FROM STDIN",
            table.quoted(),
            columns
                .iter()
                .map(|name| quote(name))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let mut step = (self.cap / (BLOCK_BYTES * 4)).max(1);
        let (mut from, mut part, mut total) = (0u64, 0u32, 0u64);
        while from < blocks {
            self.check_cancel()?;
            let to = (from.saturating_add(step) < blocks).then(|| from + step);
            let path = self.next_temp();
            let range = BlockRange {
                table,
                columns: &columns,
                from,
                to,
            };
            let span = process!(debug, "control.backup_piece", piece = %table.qualified());
            let outcome = observe(
                span,
                self.snapshot
                    .copy_blocks(&range, &path, self.cap, &self.state.cancel),
            )
            .await?;
            let CopyOutcome::Done { bytes, rows } = outcome else {
                if step == 1 {
                    return Err(BackupError::PieceTooLarge(table.qualified()));
                }
                step = (step / 2).max(1);
                continue;
            };
            let span_blocks = to.unwrap_or(blocks).saturating_sub(from).max(1);
            if rows > 0 {
                part += 1;
                let piece = Piece {
                    section: Some("data".to_string()),
                    table: Some(table.qualified()),
                    rows: Some(rows),
                    load: Some(load.clone()),
                    ..Piece::new(
                        format!("data/{}.{part:04}.copy", table.qualified()),
                        PieceKind::Copy,
                    )
                };
                self.writer
                    .add(PieceFile {
                        path,
                        compress: true,
                        piece,
                    })
                    .await?;
            } else {
                let _ = tokio::fs::remove_file(&path).await;
            }
            total += rows;
            if bytes > 0 {
                let per_block = (bytes / span_blocks).max(1);
                step = (self.cap / 10 * 6 / per_block).clamp(1, step.saturating_mul(8));
            }
            match to {
                Some(next) => from = next,
                None => break,
            }
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests;
