use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::*;

fn sample(day: &str, subject: &str, bytes: i64) -> SampleRow {
    SampleRow {
        day: day.to_string(),
        subject: subject.to_string(),
        bytes,
    }
}

fn write(path: &Path, bytes: usize) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("a folder");
    }
    std::fs::write(path, vec![b'x'; bytes]).expect("a file");
}

#[test]
fn the_subjects_are_the_four_sample_names_in_a_fixed_order() {
    let sizes = Sizes {
        archive: Some(1),
        backups: Some(2),
        exports: None,
        database: Some(4),
    };
    assert_eq!(
        sizes.subjects(),
        [
            ("size:archive", Some(1)),
            ("size:backups", Some(2)),
            ("size:exports", None),
            ("size:database", Some(4)),
        ]
    );
}

#[test]
fn sizes_are_read_back_from_the_newest_sample_of_each_subject() {
    let rows = vec![
        sample("2026-12-19", ARCHIVE, 10),
        sample("2026-12-20", ARCHIVE, 20),
        sample("2026-12-20", BACKUPS, 30),
        sample("2026-12-20", DATABASE, 40),
        sample("2026-12-20", "free:archive", 999),
        sample("2026-12-20", "size:unknown", 999),
    ];
    assert_eq!(
        Sizes::from_samples(&rows),
        Sizes {
            archive: Some(20),
            backups: Some(30),
            exports: None,
            database: Some(40),
        }
    );
}

#[test]
fn no_samples_is_no_sizes() {
    assert_eq!(Sizes::from_samples(&[]), Sizes::default());
}

#[test]
fn a_folder_weighs_the_bytes_of_every_file_below_it() {
    let root = tempfile::tempdir().expect("a directory");
    write(&root.path().join("a.bin"), 3);
    write(&root.path().join("sub").join("b.bin"), 5);
    write(&root.path().join("sub").join("deeper").join("c.bin"), 7);
    std::fs::create_dir_all(root.path().join("empty")).expect("a folder");
    assert_eq!(dir_size(root.path(), &CancellationToken::new()), Some(15));
}

#[test]
fn an_empty_or_missing_folder_weighs_nothing() {
    let root = tempfile::tempdir().expect("a directory");
    assert_eq!(dir_size(root.path(), &CancellationToken::new()), Some(0));
    assert_eq!(
        dir_size(&root.path().join("nowhere"), &CancellationToken::new()),
        Some(0)
    );
}

#[test]
fn a_walk_that_is_cancelled_half_way_says_so_instead_of_a_wrong_size() {
    let root = tempfile::tempdir().expect("a directory");
    write(&root.path().join("a.bin"), 3);
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert_eq!(dir_size(root.path(), &cancel), None);
}

#[cfg(unix)]
#[test]
fn links_are_neither_followed_nor_counted() {
    let outside = tempfile::tempdir().expect("a directory");
    write(&outside.path().join("big.bin"), 1000);
    let root = tempfile::tempdir().expect("a directory");
    write(&root.path().join("own.bin"), 4);
    std::os::unix::fs::symlink(outside.path(), root.path().join("to_folder")).expect("a link");
    std::os::unix::fs::symlink(outside.path().join("big.bin"), root.path().join("to_file"))
        .expect("a link");
    assert_eq!(dir_size(root.path(), &CancellationToken::new()), Some(4));
}

#[tokio::test]
async fn the_three_folders_are_measured_and_the_database_is_left_to_the_caller() {
    let root = tempfile::tempdir().expect("a directory");
    let paths = DataPaths {
        archive: root.path().join("archive"),
        config: root.path().join("config"),
        exports: root.path().join("exports"),
        backups: root.path().join("backups"),
        models: root.path().join("models"),
        session: root.path().join("session"),
    };
    write(&paths.archive.join("chat").join("part.jsonl"), 4);
    write(&paths.backups.join("one").join("db.zip"), 6);
    let sizes = measure_folders(&paths, &CancellationToken::new()).await;
    assert_eq!(
        sizes,
        Sizes {
            archive: Some(4),
            backups: Some(6),
            exports: Some(0),
            database: None,
        }
    );
}

proptest! {
    #[test]
    fn the_samples_of_a_day_read_back_as_they_were_written(
        archive in proptest::option::of(0u64..i64::MAX as u64),
        backups in proptest::option::of(0u64..i64::MAX as u64),
        exports in proptest::option::of(0u64..i64::MAX as u64),
        database in proptest::option::of(0u64..i64::MAX as u64),
    ) {
        let sizes = Sizes { archive, backups, exports, database };
        let rows: Vec<SampleRow> = sizes
            .subjects()
            .into_iter()
            .filter_map(|(subject, value)| {
                value.map(|bytes| sample("2026-12-20", subject, i64::try_from(bytes).expect("fits")))
            })
            .collect();
        prop_assert_eq!(Sizes::from_samples(&rows), sizes);
    }
}
