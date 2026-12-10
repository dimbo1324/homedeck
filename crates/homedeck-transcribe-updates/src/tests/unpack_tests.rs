use std::io::Write;
use std::path::Path;

use crate::UpdateError;
use crate::unpack::{find_executable, unpack};

enum Member<'a> {
    File(&'a str, &'a [u8], u32),
    Dir(&'a str),
    Symlink(&'a str, &'a str),
    Hardlink(&'a str, &'a str),
    Fifo(&'a str),
}

fn raw_header(name: &str, kind: tar::EntryType, size: u64, mode: u32) -> tar::Header {
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(kind);
    header.set_size(size);
    header.set_mode(mode);
    let old = header.as_old_mut();
    old.name[..name.len()].copy_from_slice(name.as_bytes());
    header
}

fn tar_gz(members: &[Member<'_>]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for member in members {
        match member {
            Member::File(name, data, mode) => {
                let mut header =
                    raw_header(name, tar::EntryType::Regular, data.len() as u64, *mode);
                header.set_cksum();
                builder.append(&header, *data).unwrap();
            }
            Member::Dir(name) => {
                let mut header = raw_header(name, tar::EntryType::Directory, 0, 0o755);
                header.set_cksum();
                builder.append(&header, std::io::empty()).unwrap();
            }
            Member::Symlink(name, target) | Member::Hardlink(name, target) => {
                let kind = if matches!(member, Member::Symlink(..)) {
                    tar::EntryType::Symlink
                } else {
                    tar::EntryType::Link
                };
                let mut header = raw_header(name, kind, 0, 0o777);
                header.as_old_mut().linkname[..target.len()].copy_from_slice(target.as_bytes());
                header.set_cksum();
                builder.append(&header, std::io::empty()).unwrap();
            }
            Member::Fifo(name) => {
                let mut header = raw_header(name, tar::EntryType::Fifo, 0, 0o644);
                header.set_cksum();
                builder.append(&header, std::io::empty()).unwrap();
            }
        }
    }
    let tar_bytes = builder.into_inner().unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&tar_bytes).unwrap();
    encoder.finish().unwrap()
}

fn unpack_members(members: &[Member<'_>]) -> (tempfile::TempDir, Result<(), UpdateError>) {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("engine.tar.gz");
    std::fs::write(&archive, tar_gz(members)).unwrap();
    std::fs::create_dir_all(dir.path().join("out")).unwrap();
    let result = unpack("engine:gpu", &archive, &dir.path().join("out"));
    (dir, result)
}

fn outside_is_untouched(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .all(|entry| matches!(entry.file_name().to_str(), Some("out" | "engine.tar.gz")))
}

#[test]
fn a_tarball_is_unpacked_with_files_folders_and_the_executable_found() {
    let (dir, result) = unpack_members(&[
        Member::Dir("crispasr/"),
        Member::Dir("crispasr/lib"),
        Member::File("crispasr/crispasr", b"#!bin", 0o755),
        Member::File("crispasr/lib/libggml.so.1.2", b"library", 0o644),
    ]);
    result.unwrap();
    let out = dir.path().join("out");
    assert_eq!(
        std::fs::read(out.join("crispasr/lib/libggml.so.1.2")).unwrap(),
        b"library"
    );
    let exe = find_executable(&out, "crispasr").unwrap();
    assert_eq!(exe, out.join("crispasr/crispasr"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&exe).unwrap().permissions().mode() & 0o111,
            0o111
        );
    }
}

#[test]
fn a_link_that_stays_inside_the_archive_becomes_a_copy() {
    let (dir, result) = unpack_members(&[
        Member::File("lib/libggml.so.1.2", b"library", 0o644),
        Member::Symlink("lib/libggml.so.1", "libggml.so.1.2"),
        Member::Symlink("lib/libggml.so", "libggml.so.1"),
        Member::Hardlink("lib/hard.so", "lib/libggml.so.1.2"),
        Member::Symlink("bin/tool", "../lib/libggml.so.1.2"),
    ]);
    result.unwrap();
    let out = dir.path().join("out");
    for name in [
        "lib/libggml.so.1",
        "lib/libggml.so",
        "lib/hard.so",
        "bin/tool",
    ] {
        let path = out.join(name);
        assert_eq!(std::fs::read(&path).unwrap(), b"library", "{name}");
        assert!(
            !std::fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink(),
            "{name} must be a real file"
        );
    }
}

#[test]
fn a_traversal_entry_is_refused_and_nothing_lands_outside() {
    for name in [
        "../evil.txt",
        "a/../../evil.txt",
        "/etc/evil.txt",
        "..\\evil.txt",
        "C:evil.txt",
    ] {
        let (dir, result) = unpack_members(&[
            Member::File("fine.txt", b"ok", 0o644),
            Member::File(name, b"evil", 0o644),
        ]);
        assert!(
            matches!(result, Err(UpdateError::Extract { .. })),
            "{name}: {result:?}"
        );
        assert!(outside_is_untouched(dir.path()), "{name}");
    }
}

#[test]
fn a_name_windows_would_read_differently_is_refused() {
    for name in [
        "bin/crispasr.exe:stream",
        "bin/con",
        "bin/NUL.txt",
        "bin/trailing.",
        "bin/trailing ",
        "lpt1/x",
    ] {
        let (_dir, result) = unpack_members(&[Member::File(name, b"x", 0o644)]);
        assert!(
            matches!(result, Err(UpdateError::Extract { .. })),
            "{name}: {result:?}"
        );
    }
    let (_dir, result) = unpack_members(&[Member::File("bin/console.dll", b"x", 0o644)]);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn a_link_pointing_outside_the_archive_is_refused() {
    for target in ["../../outside", "/etc/passwd", "..", "a/../../b"] {
        let (dir, result) = unpack_members(&[Member::Symlink("lib/escape", target)]);
        assert!(
            matches!(result, Err(UpdateError::Extract { .. })),
            "{target}: {result:?}"
        );
        assert!(outside_is_untouched(dir.path()));
    }
}

#[test]
fn a_dangling_link_a_hard_link_outside_and_odd_entry_kinds_are_refused() {
    for member in [
        Member::Symlink("lib/dangling", "nothing-here"),
        Member::Hardlink("lib/hard", "../outside"),
        Member::Fifo("pipe"),
    ] {
        let (_dir, result) = unpack_members(&[member]);
        assert!(
            matches!(result, Err(UpdateError::Extract { .. })),
            "{result:?}"
        );
    }
}

#[test]
fn a_link_loop_is_refused() {
    let (_dir, result) = unpack_members(&[Member::Symlink("a", "b"), Member::Symlink("b", "a")]);
    assert!(
        matches!(result, Err(UpdateError::Extract { .. })),
        "{result:?}"
    );
}

#[test]
fn an_entry_nested_too_deeply_is_refused() {
    let name = format!("{}f", "d/".repeat(40));
    let (_dir, result) = unpack_members(&[Member::File(&name, b"x", 0o644)]);
    assert!(
        matches!(result, Err(UpdateError::Extract { .. })),
        "{result:?}"
    );
}

#[test]
fn only_zip_and_tar_gz_are_unpacked() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("engine.rar");
    std::fs::write(&archive, b"x").unwrap();
    assert!(matches!(
        unpack("engine:gpu", &archive, dir.path()),
        Err(UpdateError::Extract { .. })
    ));
}

#[test]
fn the_executable_is_searched_a_few_levels_deep_and_never_through_links() {
    let dir = tempfile::tempdir().unwrap();
    let deep = dir.path().join("a/b/c/d");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("Crispasr.EXE"), b"x").unwrap();
    assert_eq!(
        find_executable(dir.path(), "crispasr.exe"),
        Some(deep.join("Crispasr.EXE"))
    );

    let too_deep = dir.path().join("p/q/r/s/t");
    std::fs::create_dir_all(&too_deep).unwrap();
    std::fs::write(too_deep.join("other"), b"x").unwrap();
    assert_eq!(find_executable(dir.path(), "other"), None);
    assert_eq!(find_executable(dir.path(), "absent"), None);
}

#[test]
fn a_tar_entry_declaring_more_than_the_entry_limit_is_refused_without_reading_it() {
    let mut header = raw_header(
        "big.bin",
        tar::EntryType::Regular,
        3 * 1024 * 1024 * 1024,
        0o644,
    );
    header.set_cksum();
    let mut builder = tar::Builder::new(Vec::new());
    builder.append(&header, std::io::empty()).unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&builder.into_inner().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("engine.tar.gz");
    std::fs::write(&archive, encoder.finish().unwrap()).unwrap();
    std::fs::create_dir_all(dir.path().join("out")).unwrap();

    let result = unpack("engine:gpu", &archive, &dir.path().join("out"));

    let Err(UpdateError::Extract { reason, .. }) = result else {
        panic!("{result:?}");
    };
    assert!(reason.contains("larger than"), "{reason}");
    assert!(!dir.path().join("out/big.bin").exists());
}

#[test]
fn a_tar_with_more_entries_than_allowed_is_refused() {
    let members: Vec<Member<'_>> = (0..=crate::unpack::MAX_ENTRIES)
        .map(|_| Member::Dir("d"))
        .collect();
    let (_dir, result) = unpack_members(&members);
    let Err(UpdateError::Extract { reason, .. }) = result else {
        panic!("{result:?}");
    };
    assert!(reason.contains("entries"), "{reason}");
}

#[test]
fn a_repeated_tar_entry_keeps_the_last_one_and_stays_inside_the_folder() {
    let (dir, result) = unpack_members(&[
        Member::File("bin/crispasr.exe", b"first", 0o755),
        Member::File("bin/crispasr.exe", b"second", 0o755),
    ]);
    result.unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("out/bin/crispasr.exe")).unwrap(),
        b"second"
    );
    assert!(outside_is_untouched(dir.path()));
}

#[test]
fn a_tar_file_under_a_name_that_is_also_a_folder_is_refused_not_merged() {
    let (_dir, result) = unpack_members(&[
        Member::File("bin", b"a file", 0o644),
        Member::File("bin/crispasr.exe", b"under it", 0o755),
    ]);
    assert!(
        matches!(result, Err(UpdateError::Extract { .. })),
        "{result:?}"
    );
}

#[test]
fn a_tar_link_to_a_folder_or_through_a_folder_outside_is_refused() {
    for member in [
        Member::Symlink("lib/dir-link", "."),
        Member::Symlink("lib/up", "../.."),
        Member::Hardlink("lib/hard", "/etc/passwd"),
        Member::Hardlink("lib/hard", "a/../../etc/passwd"),
    ] {
        let (dir, result) = unpack_members(&[Member::File("a/f", b"x", 0o644), member]);
        assert!(
            matches!(result, Err(UpdateError::Extract { .. })),
            "{result:?}"
        );
        assert!(outside_is_untouched(dir.path()));
    }
}

#[test]
fn a_truncated_or_corrupt_tarball_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = tar_gz(&[Member::File("bin/crispasr.exe", &[9u8; 20_000], 0o755)]);
    for (name, content) in [
        ("cut.tar.gz", bytes[..bytes.len() / 2].to_vec()),
        ("junk.tar.gz", b"this is not gzip".to_vec()),
        ("empty.tar.gz", Vec::new()),
    ] {
        let archive = dir.path().join(name);
        std::fs::write(&archive, content).unwrap();
        let out = dir.path().join(format!("out-{name}"));
        std::fs::create_dir_all(&out).unwrap();
        let result = unpack("engine:gpu", &archive, &out);
        assert!(
            matches!(result, Err(UpdateError::Extract { .. })),
            "{name}: {result:?}"
        );
    }
}

#[test]
fn a_cancelled_unpack_stops_before_writing_anything() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("engine.tar.gz");
    std::fs::write(
        &archive,
        tar_gz(&[Member::File("bin/crispasr", b"engine", 0o755)]),
    )
    .unwrap();
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let cancel = homedeck_core::CancellationToken::new();
    cancel.cancel();

    let result = crate::unpack::unpack_cancellable("engine:gpu", &archive, &out, &cancel);

    assert!(matches!(result, Err(UpdateError::Cancelled)), "{result:?}");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
}
