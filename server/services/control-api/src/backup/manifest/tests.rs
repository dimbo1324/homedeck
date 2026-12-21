use jiff::Timestamp;
use pretty_assertions::assert_eq;

use super::*;

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).expect("an instant")
}

fn data_piece(name: &str, table: &str, rows: u64) -> Piece {
    Piece {
        section: Some("data".to_string()),
        table: Some(table.to_string()),
        rows: Some(rows),
        ..Piece::new(name, PieceKind::PgDump)
    }
}

fn sample() -> Manifest {
    Manifest {
        format: FORMAT,
        kind: Kind::Postgres,
        id: "2026-12-21T03-00-00Z".to_string(),
        server_version: "0.1.0".to_string(),
        postgres_version: Some("17.5".to_string()),
        schema_version: Some(12),
        started_at: at(1_800_000_000),
        finished_at: at(1_800_000_060),
        max_volume_bytes: 4_000_000_000,
        covers_from: None,
        covers_to: None,
        tables: vec![
            TableRows {
                table: "public.chats".into(),
                rows: 3,
            },
            TableRows {
                table: "public.messages_2026_12".into(),
                rows: 10,
            },
        ],
        volumes: vec![
            VolumeEntry {
                number: 1,
                file: "homedeck-db-x-001.zip".into(),
                bytes: 100,
                sha256: "aa".into(),
                pieces: vec![
                    Piece::new("schema/pre-data.dump", PieceKind::PgDump),
                    data_piece("data/public.chats.dump", "public.chats", 3),
                ],
            },
            VolumeEntry {
                number: 2,
                file: "homedeck-db-x-002.zip".into(),
                bytes: 50,
                sha256: "bb".into(),
                pieces: vec![
                    data_piece(
                        "data/public.messages_2026_12.0001.copy",
                        "public.messages_2026_12",
                        6,
                    ),
                    data_piece(
                        "data/public.messages_2026_12.0002.copy",
                        "public.messages_2026_12",
                        4,
                    ),
                ],
            },
        ],
    }
}

#[tokio::test]
async fn a_manifest_survives_a_round_trip_through_its_file() {
    let dir = tempfile::tempdir().expect("a directory");
    let manifest = sample();
    write(dir.path(), &manifest).await.expect("written");
    assert!(!dir.path().join("manifest.json.partial").exists());
    assert_eq!(read(dir.path()).await.expect("read"), manifest);
}

#[test]
fn totals_and_per_table_rows_add_up_across_volumes() {
    let manifest = sample();
    assert_eq!(manifest.bytes(), 150);
    assert_eq!(manifest.piece_count(), 4);
    let rows = manifest.piece_rows_by_table();
    assert_eq!(rows.get("public.chats"), Some(&3));
    assert_eq!(rows.get("public.messages_2026_12"), Some(&10));
    assert_eq!(rows.len(), 2);
}

#[test]
fn absent_optional_fields_are_not_written_and_read_back_as_none() {
    let json = serde_json::to_string(&Piece::new("a", PieceKind::Log)).expect("json");
    assert!(!json.contains("rows") && !json.contains("table") && !json.contains("load"));
    let piece: Piece = serde_json::from_str(&json).expect("a piece");
    assert_eq!(piece, Piece::new("a", PieceKind::Log));
}

#[test]
fn kinds_name_their_folder_and_their_files() {
    assert_eq!(Kind::Postgres.directory(), "postgres");
    assert_eq!(Kind::Logs.directory(), "logs");
    assert_eq!(Kind::Postgres.file_prefix(), "homedeck-db");
    assert_eq!(Kind::Logs.file_prefix(), "homedeck-logs");
    assert_eq!(
        serde_json::to_string(&PieceKind::PgDump).expect("json"),
        "\"pg_dump\""
    );
}

#[tokio::test]
async fn a_missing_manifest_is_a_not_found_io_error() {
    let dir = tempfile::tempdir().expect("a directory");
    let error = read(dir.path()).await.expect_err("missing");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}
