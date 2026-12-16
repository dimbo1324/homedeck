use std::fs;
use std::path::{Path, PathBuf};

use homedeck_archive::{ArchiveFormat, ExtractLimits, PackResult, pack_files};
use homedeck_core::CancellationToken;

use super::files::list_files;
use super::import::stage_and_check;
use super::verify::verify_pack;
use super::{PacksError, Result, pack_dir, read_manifest};

/// Packs a pack folder into one `.zip` or `.7z`, after its own checksums were checked. The
/// archive may not be written inside the pack.
pub fn export_pack(
    pack_dir: &Path,
    archive_path: &Path,
    format: ArchiveFormat,
    cancel: &CancellationToken,
) -> Result<PackResult> {
    if !matches!(format, ArchiveFormat::Zip | ArchiveFormat::SevenZip) {
        return Err(PacksError::Format(format.as_str().to_string()));
    }
    if archive_path.starts_with(pack_dir) {
        return Err(PacksError::Unsafe(
            "the archive would be written inside the pack".to_string(),
        ));
    }
    read_manifest(pack_dir)?;
    let report = verify_pack(pack_dir)?;
    if !report.is_clean() {
        return Err(PacksError::Mismatch {
            changed: report.changed.len(),
            missing: report.missing.len(),
            unlisted: report.unlisted.len(),
        });
    }
    let files: Vec<PathBuf> = list_files(pack_dir)?
        .into_iter()
        .map(|file| PathBuf::from(file.rel))
        .collect();
    Ok(pack_files(pack_dir, &files, archive_path, format, cancel)?)
}

/// "Export and delete": writes the archive, reads it back as an import would (extracted into
/// a scratch folder and checked against its checksums), and only then deletes the pack folder.
pub fn export_and_remove(
    packs_root: &Path,
    id: &str,
    archive_path: &Path,
    format: ArchiveFormat,
    limits: ExtractLimits,
    cancel: &CancellationToken,
) -> Result<PackResult> {
    let dir = pack_dir(packs_root, id)?;
    if fs::symlink_metadata(&dir).is_ok_and(|meta| !meta.is_dir()) || !dir.is_dir() {
        return Err(PacksError::NoSuchPack(id.to_string()));
    }
    let result = export_pack(&dir, archive_path, format, cancel)?;
    let (scratch, manifest) = stage_and_check(archive_path, packs_root, limits, cancel)?;
    let _ = fs::remove_dir_all(&scratch);
    if manifest.id != id {
        return Err(PacksError::Unsafe(
            "the exported archive holds another pack".to_string(),
        ));
    }
    fs::remove_dir_all(&dir).map_err(|source| PacksError::io("delete", &dir, source))?;
    Ok(result)
}
