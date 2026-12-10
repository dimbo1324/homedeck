use std::io::{Cursor, Write};
use std::path::Path;

use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use crate::UpdateError;
use crate::unpack::{MAX_DEPTH, MAX_ENTRIES, unpack};

fn options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .unix_permissions(0o644)
}

fn build(fill: impl FnOnce(&mut zip::ZipWriter<Cursor<Vec<u8>>>)) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    fill(&mut writer);
    writer.finish().unwrap().into_inner()
}

fn file(writer: &mut zip::ZipWriter<Cursor<Vec<u8>>>, name: &str, data: &[u8]) {
    writer.start_file(name, options()).unwrap();
    writer.write_all(data).unwrap();
}

fn unpack_zip(bytes: &[u8]) -> (tempfile::TempDir, Result<(), UpdateError>) {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("engine.zip");
    std::fs::write(&archive, bytes).unwrap();
    std::fs::create_dir_all(dir.path().join("out")).unwrap();
    let result = unpack("engine:gpu", &archive, &dir.path().join("out"));
    (dir, result)
}

fn nothing_outside(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .all(|entry| matches!(entry.file_name().to_str(), Some("out" | "engine.zip")))
}

fn is_extract(result: &Result<(), UpdateError>) -> bool {
    matches!(result, Err(UpdateError::Extract { .. }))
}

#[test]
fn a_zip_is_unpacked_with_folders_and_files() {
    let bytes = build(|writer| {
        writer.add_directory("engine-1/", options()).unwrap();
        file(writer, "engine-1/bin/crispasr.exe", b"binary");
        file(writer, "engine-1/lib/a.dll", b"lib");
    });
    let (dir, result) = unpack_zip(&bytes);
    result.unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("out/engine-1/bin/crispasr.exe")).unwrap(),
        b"binary"
    );
    assert_eq!(
        std::fs::read(dir.path().join("out/engine-1/lib/a.dll")).unwrap(),
        b"lib"
    );
}

#[test]
fn a_zip_entry_that_climbs_out_of_the_folder_is_refused_and_nothing_lands_outside() {
    for name in [
        "../evil.txt",
        "a/../../evil.txt",
        "/abs/evil.txt",
        "..\\evil.txt",
        "a/..\\..\\evil.txt",
        "\\\\server\\share\\evil.txt",
    ] {
        let bytes = build(|writer| {
            file(writer, "fine.txt", b"ok");
            file(writer, name, b"evil");
        });
        let (dir, result) = unpack_zip(&bytes);
        assert!(is_extract(&result), "{name}: {result:?}");
        assert!(nothing_outside(dir.path()), "{name}");
    }
}

#[test]
fn a_zip_symlink_entry_is_written_as_a_plain_file_never_as_a_link() {
    let bytes = build(|writer| {
        writer
            .add_symlink("lib/escape", "../../../etc/passwd", options())
            .unwrap();
        file(writer, "lib/ok.txt", b"ok");
    });
    let (dir, result) = unpack_zip(&bytes);
    result.unwrap();
    let written = dir.path().join("out/lib/escape");
    let meta = std::fs::symlink_metadata(&written).unwrap();
    assert!(meta.is_file() && !meta.file_type().is_symlink());
    assert!(nothing_outside(dir.path()));
}

#[test]
fn a_zip_with_more_entries_than_allowed_is_refused_before_anything_is_written() {
    let bytes = build(|writer| {
        for index in 0..=MAX_ENTRIES {
            file(writer, &format!("f/{index}"), b"");
        }
    });
    let (dir, result) = unpack_zip(&bytes);
    assert!(is_extract(&result), "{result:?}");
    assert!(!dir.path().join("out/f").exists());
}

#[test]
fn a_zip_entry_nested_deeper_than_allowed_is_refused() {
    let name = format!("{}f", "d/".repeat(MAX_DEPTH + 10));
    let bytes = build(|writer| file(writer, &name, b"x"));
    let (_dir, result) = unpack_zip(&bytes);
    assert!(is_extract(&result), "{result:?}");
}

#[test]
fn a_file_that_is_not_a_zip_is_refused() {
    for bytes in [&b""[..], b"PK", b"not a zip at all", &[0u8; 64][..]] {
        let (_dir, result) = unpack_zip(bytes);
        assert!(is_extract(&result), "{result:?}");
    }
}

#[test]
fn a_zip_cut_off_before_its_directory_is_refused() {
    let bytes = build(|writer| file(writer, "a", &[7u8; 4_000]));
    let (_dir, result) = unpack_zip(&bytes[..bytes.len() - 30]);
    assert!(is_extract(&result), "{result:?}");
}

#[cfg(windows)]
#[test]
fn on_windows_a_zip_entry_named_like_a_device_is_not_extracted() {
    for name in ["bin/con", "bin/NUL.txt", "bin/aux", "bin/com1", "lpt9/x"] {
        let bytes = build(|writer| file(writer, name, b"x"));
        let (dir, result) = unpack_zip(&bytes);
        assert!(is_extract(&result), "{name}: {result:?}");
        assert!(nothing_outside(dir.path()), "{name}");
    }
}

#[cfg(windows)]
#[test]
fn on_windows_a_zip_entry_with_a_drive_or_stream_name_is_not_extracted() {
    for name in [
        "C:/evil.txt",
        "C:\\evil.txt",
        "bin/crispasr.exe:stream",
        "bin/a:b",
    ] {
        let bytes = build(|writer| file(writer, name, b"x"));
        let (dir, result) = unpack_zip(&bytes);
        assert!(is_extract(&result), "{name}: {result:?}");
        assert!(nothing_outside(dir.path()), "{name}");
    }
}
