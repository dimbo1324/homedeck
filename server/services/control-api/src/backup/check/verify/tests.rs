use std::path::PathBuf;

use jiff::Timestamp;
use tokio_util::sync::CancellationToken;

use super::{extract, volumes};
use crate::backup::manifest::{FORMAT, Kind, Manifest, Piece, PieceKind, TableRows};
use crate::backup::pack::{PieceFile, VolumeWriter};

struct Set {
    dir: tempfile::TempDir,
    manifest: Manifest,
}

fn data_piece(name: &str, table: &str, rows: u64) -> Piece {
    Piece {
        section: Some("data".to_string()),
        table: Some(table.to_string()),
        rows: Some(rows),
        ..Piece::new(name, PieceKind::PgDump)
    }
}

async fn build() -> Set {
    let dir = tempfile::tempdir().expect("a directory");
    let stage = tempfile::tempdir().expect("a directory");
    let mut writer = VolumeWriter::new(
        dir.path().to_path_buf(),
        Kind::Postgres,
        "2026-12-21T03-00-00Z".into(),
        150_000,
        CancellationToken::new(),
    );
    for (name, table, rows, seed) in [
        ("data/public.a.dump", "public.a", 3, 1u8),
        ("data/public.b.dump", "public.b", 5, 2u8),
        ("data/public.c.dump", "public.c", 0, 3u8),
    ] {
        let path: PathBuf = stage.path().join(name.replace('/', "_"));
        let bytes: Vec<u8> = (0..100_000usize)
            .map(|n| seed.wrapping_add((n % 200) as u8))
            .collect();
        std::fs::write(&path, bytes).expect("a piece");
        writer
            .add(PieceFile {
                path,
                compress: false,
                piece: data_piece(name, table, rows),
            })
            .await
            .expect("added");
    }
    let volumes = writer.finish().await.expect("finished");
    assert_eq!(volumes.len(), 3, "a volume per 100 kB piece");
    let at = Timestamp::from_second(1_800_000_000).expect("an instant");
    let manifest = Manifest {
        format: FORMAT,
        kind: Kind::Postgres,
        id: "2026-12-21T03-00-00Z".into(),
        server_version: "0.1.0".into(),
        postgres_version: None,
        schema_version: None,
        started_at: at,
        finished_at: at,
        max_volume_bytes: 150_000,
        covers_from: None,
        covers_to: None,
        tables: vec![
            TableRows {
                table: "public.a".into(),
                rows: 3,
            },
            TableRows {
                table: "public.b".into(),
                rows: 5,
            },
            TableRows {
                table: "public.c".into(),
                rows: 0,
            },
        ],
        volumes,
    };
    Set { dir, manifest }
}

fn check(set: &Set) -> Vec<String> {
    volumes(set.dir.path(), &set.manifest, &CancellationToken::new()).expect("checked")
}

#[tokio::test]
async fn an_intact_set_has_nothing_wrong() {
    let set = build().await;
    assert_eq!(check(&set), Vec::<String>::new());
}

#[tokio::test]
async fn one_changed_byte_names_the_volume_it_is_in() {
    let set = build().await;
    let path = set.dir.path().join(&set.manifest.volumes[1].file);
    let mut bytes = std::fs::read(&path).expect("a volume");
    bytes[50_000] ^= 0x01;
    std::fs::write(&path, bytes).expect("tampered");
    let failures = check(&set);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].starts_with("volume 2 ("), "{failures:?}");
    assert!(failures[0].contains("SHA-256"), "{failures:?}");
}

#[tokio::test]
async fn a_dropped_volume_is_reported_as_missing() {
    let set = build().await;
    std::fs::remove_file(set.dir.path().join(&set.manifest.volumes[2].file)).expect("removed");
    let failures = check(&set);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].starts_with("volume 3 (") && failures[0].ends_with("is missing"),
        "{failures:?}"
    );
}

#[tokio::test]
async fn a_volume_of_another_size_is_reported_before_it_is_hashed() {
    let set = build().await;
    let path = set.dir.path().join(&set.manifest.volumes[0].file);
    let mut bytes = std::fs::read(&path).expect("a volume");
    bytes.push(0);
    std::fs::write(&path, bytes).expect("grown");
    let failures = check(&set);
    assert!(
        failures[0].contains("bytes, the manifest says"),
        "{failures:?}"
    );
}

#[tokio::test]
async fn a_wrong_row_count_in_the_manifest_names_the_table() {
    let mut set = build().await;
    set.manifest.tables[1].rows = 6;
    let failures = check(&set);
    assert_eq!(
        failures,
        ["table public.b: its pieces hold 5 rows, the manifest lists 6"]
    );
}

#[tokio::test]
async fn a_table_with_pieces_but_no_manifest_entry_is_reported() {
    let mut set = build().await;
    set.manifest
        .tables
        .retain(|entry| entry.table != "public.a");
    let failures = check(&set);
    assert_eq!(
        failures,
        ["table public.a has pieces but is not in the manifest"]
    );
}

#[tokio::test]
async fn a_manifest_that_disagrees_with_a_volumes_own_description_is_reported() {
    let mut set = build().await;
    set.manifest.volumes[0].pieces[0].sha256 = "ff".repeat(32);
    let failures = check(&set);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].contains("volume.json differs from the manifest"),
        "{failures:?}"
    );
}

#[tokio::test]
async fn volumes_listed_out_of_order_are_reported() {
    let mut set = build().await;
    set.manifest.volumes.swap(0, 1);
    let failures = check(&set);
    assert!(
        failures
            .iter()
            .any(|failure| failure.contains("is listed in position")),
        "{failures:?}"
    );
}

#[tokio::test]
async fn extracting_a_piece_returns_its_hash_and_size() {
    let set = build().await;
    let volume = &set.manifest.volumes[0];
    let piece = &volume.pieces[0];
    let out = set.dir.path().join("out.piece");
    let (sha256, size) = extract(
        &set.dir.path().join(&volume.file),
        &piece.name,
        &out,
        &CancellationToken::new(),
    )
    .expect("extracted");
    assert_eq!(sha256, piece.sha256);
    assert_eq!(size, piece.bytes);
    assert_eq!(std::fs::metadata(&out).expect("a file").len(), piece.bytes);
}

#[tokio::test]
async fn extracting_a_piece_that_is_not_there_is_an_error() {
    let set = build().await;
    let volume = &set.manifest.volumes[0];
    let result = extract(
        &set.dir.path().join(&volume.file),
        "data/absent.dump",
        &set.dir.path().join("out"),
        &CancellationToken::new(),
    );
    assert!(result.is_err());
}
