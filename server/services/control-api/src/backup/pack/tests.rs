use std::io::Read;

use proptest::prelude::*;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::backup::manifest::{PieceKind, VolumeJson};

fn writer(dir: &Path, limit: u64) -> VolumeWriter {
    VolumeWriter::new(
        dir.to_path_buf(),
        Kind::Postgres,
        "2026-12-21T03-00-00Z".to_string(),
        limit,
        CancellationToken::new(),
    )
}

fn content(seed: u8, size: usize) -> Vec<u8> {
    (0..size)
        .map(|index| seed.wrapping_add((index % 251) as u8))
        .collect()
}

fn stage(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name.replace('/', "_"));
    std::fs::write(&path, bytes).expect("a staged piece");
    path
}

fn piece_file(dir: &Path, name: &str, bytes: &[u8], compress: bool) -> PieceFile {
    PieceFile {
        path: stage(dir, name, bytes),
        compress,
        piece: Piece::new(name, PieceKind::PgDump),
    }
}

fn open_entry(zip_path: &Path, name: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(File::open(zip_path).expect("a volume")).expect("a zip");
    let mut out = Vec::new();
    archive
        .by_name(name)
        .expect("an entry")
        .read_to_end(&mut out)
        .expect("readable");
    out
}

#[tokio::test]
async fn pieces_fill_a_volume_and_the_next_one_starts_when_they_would_not_fit() {
    let dir = tempfile::tempdir().expect("a directory");
    let stage_dir = tempfile::tempdir().expect("a directory");
    let mut volumes = writer(dir.path(), 200_000);
    for index in 0..5 {
        let bytes = content(index, 70_000);
        volumes
            .add(piece_file(
                stage_dir.path(),
                &format!("p{index}"),
                &bytes,
                false,
            ))
            .await
            .expect("added");
    }
    let done = volumes.finish().await.expect("finished");
    assert_eq!(done.len(), 3, "two 70 kB pieces fit 200 kB, three do not");
    assert_eq!(
        done.iter()
            .map(|volume| volume.pieces.len())
            .collect::<Vec<_>>(),
        [2, 2, 1]
    );
    for volume in &done {
        let path = dir.path().join(&volume.file);
        assert!(volume.bytes <= 200_000);
        assert_eq!(
            std::fs::metadata(&path).expect("a file").len(),
            volume.bytes
        );
        assert_eq!(
            hash_file(&path, &CancellationToken::new()).expect("hashed"),
            volume.sha256
        );
    }
    assert_eq!(done[0].file, "homedeck-db-2026-12-21T03-00-00Z-001.zip");
    assert_eq!(done[2].file, "homedeck-db-2026-12-21T03-00-00Z-003.zip");
    assert!(
        std::fs::read_dir(dir.path())
            .expect("a listing")
            .all(|entry| {
                !entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".partial")
            })
    );
}

#[tokio::test]
async fn every_volume_opens_alone_and_describes_itself() {
    let dir = tempfile::tempdir().expect("a directory");
    let stage_dir = tempfile::tempdir().expect("a directory");
    let mut volumes = writer(dir.path(), 150_000);
    let first = content(1, 100_000);
    let second = content(2, 100_000);
    volumes
        .add(piece_file(stage_dir.path(), "data/a.dump", &first, false))
        .await
        .expect("added");
    volumes
        .add(piece_file(stage_dir.path(), "data/b.dump", &second, true))
        .await
        .expect("added");
    let done = volumes.finish().await.expect("finished");
    assert_eq!(done.len(), 2);
    assert_eq!(
        open_entry(&dir.path().join(&done[0].file), "data/a.dump"),
        first
    );
    assert_eq!(
        open_entry(&dir.path().join(&done[1].file), "data/b.dump"),
        second
    );
    for volume in &done {
        let described: VolumeJson =
            serde_json::from_slice(&open_entry(&dir.path().join(&volume.file), VOLUME_FILE))
                .expect("a volume.json");
        assert_eq!(described.backup_id, "2026-12-21T03-00-00Z");
        assert_eq!(described.volume, volume.number);
        assert_eq!(described.pieces, volume.pieces);
    }
    let piece = &done[0].pieces[0];
    assert_eq!(piece.bytes, 100_000);
    assert_eq!(piece.sha256, format!("{:x}", Sha256::digest(&first)));
}

#[tokio::test]
async fn a_piece_is_stored_as_it_is_unless_it_is_asked_to_be_compressed() {
    let dir = tempfile::tempdir().expect("a directory");
    let stage_dir = tempfile::tempdir().expect("a directory");
    let zeros = vec![0u8; 50_000];
    let mut volumes = writer(dir.path(), 1_000_000);
    volumes
        .add(piece_file(stage_dir.path(), "stored", &zeros, false))
        .await
        .expect("added");
    volumes
        .add(piece_file(stage_dir.path(), "deflated", &zeros, true))
        .await
        .expect("added");
    let done = volumes.finish().await.expect("finished");
    let mut archive =
        zip::ZipArchive::new(File::open(dir.path().join(&done[0].file)).expect("a volume"))
            .expect("a zip");
    assert_eq!(
        archive.by_name("stored").expect("entry").compression(),
        CompressionMethod::Stored
    );
    assert_eq!(
        archive.by_name("deflated").expect("entry").compression(),
        CompressionMethod::Deflated
    );
    assert!(
        done[0].bytes < 55_000,
        "the deflated copy is tiny: {}",
        done[0].bytes
    );
}

#[tokio::test]
async fn a_piece_that_cannot_fit_even_an_empty_volume_is_refused_by_name() {
    let dir = tempfile::tempdir().expect("a directory");
    let stage_dir = tempfile::tempdir().expect("a directory");
    let mut volumes = writer(dir.path(), 10_000);
    let error = volumes
        .add(piece_file(
            stage_dir.path(),
            "data/huge.dump",
            &content(3, 20_000),
            false,
        ))
        .await
        .expect_err("too large");
    assert!(matches!(error, BackupError::PieceTooLarge(name) if name == "data/huge.dump"));
}

#[tokio::test]
async fn the_staged_file_is_deleted_once_it_is_in_a_volume() {
    let dir = tempfile::tempdir().expect("a directory");
    let stage_dir = tempfile::tempdir().expect("a directory");
    let file = piece_file(stage_dir.path(), "x", b"abc", false);
    let path = file.path.clone();
    let mut volumes = writer(dir.path(), 100_000);
    volumes.add(file).await.expect("added");
    assert!(!path.exists());
}

#[tokio::test]
async fn a_cancelled_backup_stops_adding() {
    let dir = tempfile::tempdir().expect("a directory");
    let stage_dir = tempfile::tempdir().expect("a directory");
    let cancel = CancellationToken::new();
    let mut volumes = VolumeWriter::new(
        dir.path().to_path_buf(),
        Kind::Postgres,
        "id".into(),
        100_000,
        cancel.clone(),
    );
    cancel.cancel();
    let error = volumes
        .add(piece_file(stage_dir.path(), "x", b"abc", false))
        .await
        .expect_err("cancelled");
    assert!(matches!(error, BackupError::Cancelled));
}

#[tokio::test]
async fn no_pieces_make_no_volumes() {
    let dir = tempfile::tempdir().expect("a directory");
    let volumes = writer(dir.path(), 100_000);
    assert!(volumes.finish().await.expect("finished").is_empty());
}

#[test]
fn the_budget_refuses_what_would_pass_the_limit_and_counts_the_volume_json() {
    let piece = Piece::new("data/x.dump", PieceKind::PgDump);
    let mut budget = Budget::new(100_000);
    assert!(budget.is_empty());
    let cost = Cost::of(&piece, 40_000, false);
    assert!(budget.fits(cost));
    budget.add(cost);
    assert!(!budget.is_empty());
    assert!(budget.fits(cost));
    budget.add(cost);
    assert!(!budget.fits(cost), "three of 40 kB cannot be in 100 kB");
    assert!(
        !Budget::new(40_000).fits(cost),
        "the headers do not fit a volume of the piece's size"
    );
}

#[test]
fn the_piece_cap_always_leaves_room_for_the_headers() {
    let piece = Piece::new("data/x.dump", PieceKind::PgDump);
    for limit in [1_000_000, 4_000_000_000] {
        let cost = Cost::of(&piece, piece_cap(limit), false);
        assert!(Budget::new(limit).fits(cost), "{limit}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn packing_never_passes_the_limit_keeps_order_and_loses_nothing(
        sizes in proptest::collection::vec(0usize..120_000, 1..14),
        compress in proptest::collection::vec(any::<bool>(), 14),
    ) {
        let limit = 300_000u64;
        let runtime = tokio::runtime::Builder::new_current_thread().build().expect("a runtime");
        runtime.block_on(async {
            let dir = tempfile::tempdir().expect("a directory");
            let stage_dir = tempfile::tempdir().expect("a directory");
            let mut volumes = writer(dir.path(), limit);
            let mut expected = Vec::new();
            for (index, size) in sizes.iter().enumerate() {
                let bytes = content(index as u8, *size);
                let name = format!("p{index:02}");
                volumes
                    .add(piece_file(stage_dir.path(), &name, &bytes, compress[index]))
                    .await
                    .expect("added");
                expected.push((name, bytes));
            }
            let done = volumes.finish().await.expect("finished");
            let listed: Vec<&str> = done
                .iter()
                .flat_map(|volume| volume.pieces.iter().map(|piece| piece.name.as_str()))
                .collect();
            let order: Vec<&str> = expected.iter().map(|(name, _)| name.as_str()).collect();
            prop_assert_eq!(listed, order);
            for volume in &done {
                let path = dir.path().join(&volume.file);
                prop_assert!(std::fs::metadata(&path).expect("a file").len() <= limit);
                for piece in &volume.pieces {
                    let bytes = &expected.iter().find(|(name, _)| *name == piece.name).expect("known").1;
                    prop_assert_eq!(&open_entry(&path, &piece.name), bytes);
                }
            }
            Ok(())
        })?;
    }

    #[test]
    fn the_budget_is_an_upper_bound_of_the_real_volume(
        sizes in proptest::collection::vec(1usize..60_000, 1..10),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().build().expect("a runtime");
        runtime.block_on(async {
            let dir = tempfile::tempdir().expect("a directory");
            let stage_dir = tempfile::tempdir().expect("a directory");
            let limit = 10_000_000u64;
            let mut volumes = writer(dir.path(), limit);
            let mut budget = Budget::new(limit);
            for (index, size) in sizes.iter().enumerate() {
                let bytes: Vec<u8> = (0..*size).map(|n| (n.wrapping_mul(2654435761usize) >> 7) as u8).collect();
                let file = piece_file(stage_dir.path(), &format!("piece-{index}"), &bytes, true);
                budget.add(Cost::of(&file.piece, *size as u64, true));
                volumes.add(file).await.expect("added");
            }
            let done = volumes.finish().await.expect("finished");
            prop_assert_eq!(done.len(), 1);
            prop_assert!(done[0].bytes <= budget_total(&budget));
            Ok(())
        })?;
    }
}

fn budget_total(budget: &Budget) -> u64 {
    budget.total(budget.entries, budget.json)
}
