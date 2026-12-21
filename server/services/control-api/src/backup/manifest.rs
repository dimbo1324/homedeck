//! The two JSON documents of a backup: `manifest.json` beside the volumes and `volume.json`
//! inside each of them. Both name the same pieces, so a volume can be checked alone and the
//! set can be checked against the manifest.

use std::collections::BTreeMap;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub(crate) const FORMAT: u32 = 1;
pub(crate) const MANIFEST_FILE: &str = "manifest.json";
pub(crate) const VOLUME_FILE: &str = "volume.json";
pub(crate) const STAMP_FORMAT: &str = "%Y-%m-%dT%H-%M-%SZ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Postgres,
    Logs,
}

impl Kind {
    pub(crate) fn directory(self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Logs => "logs",
        }
    }

    pub(crate) fn file_prefix(self) -> &'static str {
        match self {
            Self::Postgres => "homedeck-db",
            Self::Logs => "homedeck-logs",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PieceKind {
    /// A `pg_dump -Fc` file, loaded with `pg_restore`.
    PgDump,
    /// A `COPY … TO STDOUT` text file, loaded with the piece's `load` statement.
    Copy,
    Log,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Piece {
    pub(crate) name: String,
    pub(crate) kind: PieceKind,
    pub(crate) bytes: u64,
    pub(crate) sha256: String,
    /// Rows of a table's data, lines of a log file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rows: Option<u64>,
    /// `pre-data`, `data` or `post-data`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) section: Option<String>,
    /// `schema.table`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) table: Option<String>,
    /// For a `copy` piece: the statement that loads it from standard input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) load: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) service: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) from: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) to: Option<Timestamp>,
}

impl Piece {
    pub(crate) const PLACEHOLDER_SHA: &'static str =
        "0000000000000000000000000000000000000000000000000000000000000000";

    pub(crate) fn new(name: impl Into<String>, kind: PieceKind) -> Self {
        Self {
            name: name.into(),
            kind,
            bytes: 0,
            sha256: Self::PLACEHOLDER_SHA.to_string(),
            rows: None,
            section: None,
            table: None,
            load: None,
            service: None,
            from: None,
            to: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VolumeJson {
    pub(crate) backup_id: String,
    pub(crate) volume: u32,
    pub(crate) kind: Kind,
    pub(crate) pieces: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VolumeEntry {
    pub(crate) number: u32,
    pub(crate) file: String,
    pub(crate) bytes: u64,
    pub(crate) sha256: String,
    pub(crate) pieces: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub(crate) format: u32,
    pub(crate) kind: Kind,
    pub(crate) id: String,
    pub(crate) server_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) postgres_version: Option<String>,
    /// The newest applied migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) schema_version: Option<i64>,
    pub(crate) started_at: Timestamp,
    pub(crate) finished_at: Timestamp,
    pub(crate) max_volume_bytes: u64,
    /// For a log archive, the window it covers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) covers_from: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) covers_to: Option<Timestamp>,
    /// The rows each table held at the snapshot, empty tables included: what a restore is
    /// compared with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) tables: Vec<TableRows>,
    pub(crate) volumes: Vec<VolumeEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TableRows {
    pub(crate) table: String,
    pub(crate) rows: u64,
}

impl Manifest {
    pub(crate) fn bytes(&self) -> u64 {
        self.volumes.iter().map(|volume| volume.bytes).sum()
    }

    pub(crate) fn pieces(&self) -> impl Iterator<Item = &Piece> {
        self.volumes.iter().flat_map(|volume| volume.pieces.iter())
    }

    pub(crate) fn piece_count(&self) -> usize {
        self.pieces().count()
    }

    /// Rows per `schema.table` summed over the pieces that load that table's data.
    pub(crate) fn piece_rows_by_table(&self) -> BTreeMap<String, u64> {
        let mut totals = BTreeMap::new();
        for piece in self
            .pieces()
            .filter(|piece| piece.section.as_deref() == Some("data"))
        {
            if let (Some(table), Some(rows)) = (&piece.table, piece.rows) {
                *totals.entry(table.clone()).or_insert(0) += rows;
            }
        }
        totals
    }
}

pub(crate) async fn write(directory: &Path, manifest: &Manifest) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(manifest).map_err(std::io::Error::other)?;
    let partial = directory.join(format!("{MANIFEST_FILE}.partial"));
    tokio::fs::write(&partial, bytes).await?;
    tokio::fs::rename(&partial, directory.join(MANIFEST_FILE)).await
}

pub(crate) async fn read(directory: &Path) -> std::io::Result<Manifest> {
    let bytes = tokio::fs::read(directory.join(MANIFEST_FILE)).await?;
    serde_json::from_slice(&bytes).map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests;
