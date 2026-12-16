use std::fs;
use std::path::{Path, PathBuf};

use homedeck_archive::{ArchiveFormat, ExtractLimits, extract_bundle_with_limits};
use homedeck_chats::layout::{STATE_FILE, parse_part_name};
use homedeck_core::CancellationToken;

use super::files::list_files;
use super::verify::verify_pack;
use super::zip_scan::reject_links;
use super::{
    ARCHIVE_DIR, CHECKSUMS_FILE, MANIFEST_FILE, NOTES_DIR, PackManifest, PacksError, Result,
    pack_dir, read_manifest,
};
use crate::ids::new_id;

const GIB: u64 = 1024 * 1024 * 1024;

/// What a pack may expand into: a pack of years of chats is large, but it is a few folders of
/// parts, not a tree of thousands of files nor a deep one.
pub const DEFAULT_LIMITS: ExtractLimits = ExtractLimits {
    max_total_bytes: 32 * GIB,
    max_entry_bytes: 2 * GIB,
    max_entries: 20_000,
    max_depth: 6,
};

/// Whether the relative path is one a pack may hold.
fn allowed(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    match parts[..] {
        [MANIFEST_FILE] | [CHECKSUMS_FILE] => true,
        [ARCHIVE_DIR, folder, name] => {
            !folder.starts_with('_')
                && !folder.starts_with('.')
                && (name == STATE_FILE || parse_part_name(name).is_some())
        }
        [NOTES_DIR, name] => name
            .strip_suffix(".md")
            .is_some_and(|stem| !stem.is_empty()),
        _ => false,
    }
}

fn clean(staging: &Path) {
    let _ = fs::remove_dir_all(staging);
}

/// Extracts `archive` into a scratch folder inside `packs_root` and checks it all: the layout,
/// no links, the manifest and every checksum. The scratch folder is removed on any failure.
pub(super) fn stage_and_check(
    archive: &Path,
    packs_root: &Path,
    limits: ExtractLimits,
    cancel: &CancellationToken,
) -> Result<(PathBuf, PackManifest)> {
    if !archive.is_file() {
        return Err(PacksError::Unsafe(
            "a pack is imported from one archive file".to_string(),
        ));
    }
    if matches!(
        ArchiveFormat::from_path(archive),
        Some(ArchiveFormat::Zip) | None
    ) {
        reject_links(archive)?;
    }
    fs::create_dir_all(packs_root)
        .map_err(|source| PacksError::io("create", packs_root, source))?;
    let staging = packs_root.join(format!(".import-{}", new_id()));
    fs::create_dir(&staging).map_err(|source| PacksError::io("create", &staging, source))?;
    let outcome = extract_bundle_with_limits(archive, &staging, limits, cancel)
        .map_err(PacksError::from)
        .and_then(|_| check_staged(&staging));
    match outcome {
        Ok(manifest) => Ok((staging, manifest)),
        Err(error) => {
            clean(&staging);
            Err(error)
        }
    }
}

fn check_staged(staging: &Path) -> Result<PackManifest> {
    for file in list_files(staging)? {
        if !allowed(&file.rel) {
            return Err(PacksError::Unsafe(format!(
                "{} does not belong in a pack",
                file.rel
            )));
        }
    }
    let manifest = read_manifest(staging)?;
    let report = verify_pack(staging)?;
    if !report.is_clean() {
        return Err(PacksError::Mismatch {
            changed: report.changed.len(),
            missing: report.missing.len(),
            unlisted: report.unlisted.len(),
        });
    }
    Ok(manifest)
}

/// Unpacks a pack exported by [`super::export_pack`] into `packs_root/<id>`.
///
/// Nothing reaches the final folder unless the whole archive extracted within `limits`, held
/// only the files a pack has (no links), had a valid manifest of schema 1 with a safe id, and
/// matched every checksum. An existing pack of the same id is never replaced.
pub fn import_pack(
    archive: &Path,
    packs_root: &Path,
    limits: ExtractLimits,
    cancel: &CancellationToken,
) -> Result<PackManifest> {
    let (staging, manifest) = stage_and_check(archive, packs_root, limits, cancel)?;
    let target = match pack_dir(packs_root, &manifest.id) {
        Ok(target) => target,
        Err(error) => {
            clean(&staging);
            return Err(error);
        }
    };
    if target.exists() {
        clean(&staging);
        return Err(PacksError::AlreadyExists(manifest.id));
    }
    if let Err(source) = fs::rename(&staging, &target) {
        clean(&staging);
        return Err(PacksError::io("move", &target, source));
    }
    Ok(manifest)
}
