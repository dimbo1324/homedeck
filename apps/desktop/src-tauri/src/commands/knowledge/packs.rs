//! Knowledge packs (stage T4, guide §9.11): whole months of some chats kept apart from the live
//! archive, to be carried away, brought back, and switched on for the search and the assistant.
//!
//! Packs live in the archive's `_packs` folder. Moving months out and merging them back write
//! into the live archive, so both take the archive lock and are refused while the collector
//! holds it. Importing treats the file as untrusted: the crate checks links, sizes, paths and
//! every checksum before anything reaches the packs folder.

use std::path::{Path, PathBuf};

use homedeck_archive::ArchiveFormat;
use homedeck_chats::UtcSeconds;
use homedeck_chats::layout::{iter_chat_folders, packs_dir};
use homedeck_chats::lock::ArchiveLock;
use homedeck_core::CancellationToken;
use homedeck_core::time::unix_timestamp_now;
use homedeck_knowledge::packs::{
    DEFAULT_LIMITS, PackManifest, PackRegistry, PackSelection, PacksError, create_pack,
    export_pack, import_pack, merge_back, move_out_period, pack_dir, read_manifest, verify_pack,
};

use super::blocking;
use super::{Active, Places};
use crate::dto::{
    KnowledgePack, KnowledgePackChat, KnowledgePackCheck, KnowledgePackOutcome,
    KnowledgePackSelection,
};
use crate::error::{CommandError, CommandResult, code};

impl From<PacksError> for CommandError {
    fn from(error: PacksError) -> Self {
        let coded = match &error {
            PacksError::Chats(homedeck_chats::ChatsError::Locked { .. }) => {
                Some(code::ARCHIVE_LOCKED)
            }
            PacksError::AlreadyExists(_) => Some(code::PACK_EXISTS),
            PacksError::NoSuchPack(_) => Some(code::NO_SUCH_PACK),
            PacksError::Unsafe(_)
            | PacksError::Mismatch { .. }
            | PacksError::Manifest(_)
            | PacksError::UnsupportedSchema(_)
            | PacksError::BadId(_)
            | PacksError::Format(_) => Some(code::PACK_REFUSED),
            PacksError::Nothing(_) | PacksError::Registry(_) => Some(code::KNOWLEDGE_INVALID),
            PacksError::Io { source, .. } => crate::error::io_code(source),
            _ => None,
        };
        Self::new(error).with_code(coded)
    }
}

fn now() -> UtcSeconds {
    UtcSeconds(unix_timestamp_now())
}

/// The live archive in use; the demo archive belongs to homedeck and holds no packs.
fn live_archive(places: &Places) -> CommandResult<Active> {
    let active = places.active()?;
    if active.archive.is_demo() || !active.archive.root.is_dir() {
        return Err(CommandError::coded(
            code::NOT_AN_ARCHIVE,
            "packs belong to a real archive folder, not to the demo",
        ));
    }
    Ok(active)
}

fn view(manifest: PackManifest, path: &Path, mounted: bool) -> KnowledgePack {
    KnowledgePack {
        id: manifest.id,
        title: manifest.title,
        created_at: manifest.created_at.0,
        since: manifest.since.0,
        until: manifest.until.0,
        chats: manifest
            .chats
            .into_iter()
            .map(|chat| KnowledgePackChat {
                chat_id: chat.chat_id,
                title: chat.title,
            })
            .collect(),
        records: manifest.records,
        bytes: manifest.bytes,
        mounted,
        path: homedeck_core::display_path(path),
    }
}

/// The packs beside the archive and those mounted from elsewhere.
fn packs(places: &Places) -> CommandResult<Vec<KnowledgePack>> {
    let active = live_archive(places)?;
    let registry = PackRegistry::open(&places.settings_dir)?;
    let mounted = registry.mounted();
    let mut found = Vec::new();
    let beside = packs_dir(&active.archive.root);
    let folders = if beside.is_dir() {
        iter_chat_folders(&beside)?
    } else {
        Vec::new()
    };
    for folder in folders {
        let staging = folder
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'));
        if staging {
            continue;
        }
        if let Ok(manifest) = read_manifest(&folder) {
            let is_mounted = mounted.iter().any(|pack| pack.id == manifest.id);
            found.push(view(manifest, &folder, is_mounted));
        }
    }
    for pack in mounted {
        if found.iter().all(|known| known.id != pack.id)
            && let Ok(manifest) = read_manifest(&pack.path)
        {
            found.push(view(manifest, &pack.path, true));
        }
    }
    found.sort_by_key(|pack| std::cmp::Reverse(pack.created_at));
    Ok(found)
}

/// The folder of a pack by id: beside the archive, else where the registry mounted it.
fn locate(places: &Places, id: &str) -> CommandResult<PathBuf> {
    let active = live_archive(places)?;
    let beside = pack_dir(&packs_dir(&active.archive.root), id)?;
    if beside.is_dir() {
        return Ok(beside);
    }
    PackRegistry::open(&places.settings_dir)?
        .mounted()
        .into_iter()
        .find(|pack| pack.id == id)
        .map(|pack| pack.path)
        .ok_or_else(|| CommandError::coded(code::NO_SUCH_PACK, "there is no such pack"))
}

fn pack_selection(input: &KnowledgePackSelection) -> PackSelection {
    let month = |text: &Option<String>| {
        text.as_deref()
            .map(str::trim)
            .filter(|month| !month.is_empty())
            .map(str::to_string)
    };
    PackSelection {
        chats: input.chats.clone(),
        since_month: month(&input.since_month),
        until_month: month(&input.until_month),
    }
}

fn absolute(path: &str, what: &str) -> CommandResult<PathBuf> {
    let path = PathBuf::from(path.trim());
    if path.as_os_str().is_empty() || !path.is_absolute() {
        return Err(CommandError::coded(
            code::NOT_ABSOLUTE,
            format!("{what} must be an absolute path"),
        ));
    }
    Ok(path)
}

#[tauri::command]
pub async fn knowledge_packs() -> CommandResult<Vec<KnowledgePack>> {
    blocking(|| packs(&Places::resolve()?)).await
}

/// Copies whole months of the live archive into a new pack. The archive is only read.
#[tauri::command]
pub async fn knowledge_pack_create(
    selection: KnowledgePackSelection,
) -> CommandResult<KnowledgePack> {
    blocking(move || -> CommandResult<KnowledgePack> {
        let places = Places::resolve()?;
        let active = live_archive(&places)?;
        let packs_root = packs_dir(&active.archive.root);
        let manifest = create_pack(
            &active.archive.root,
            &packs_root,
            selection.title.trim(),
            &pack_selection(&selection),
            now(),
        )?;
        let folder = pack_dir(&packs_root, &manifest.id)?;
        Ok(view(manifest, &folder, false))
    })
    .await
}

/// Moves every month before `before_month` of the chosen chats out of the live archive into
/// a pack, raising each chat's floor so the collector does not fetch them again.
#[tauri::command]
pub async fn knowledge_pack_move_out(
    title: String,
    chats: Vec<i64>,
    before_month: String,
) -> CommandResult<KnowledgePackOutcome> {
    blocking(move || -> CommandResult<KnowledgePackOutcome> {
        let places = Places::resolve()?;
        let active = live_archive(&places)?;
        let lock = ArchiveLock::acquire(&active.archive.root)?;
        let report = move_out_period(&lock, title.trim(), &chats, before_month.trim(), now())?;
        Ok(KnowledgePackOutcome {
            changed: report.moved.len() as u64,
            pack: view(report.manifest, &report.pack_dir, false),
        })
    })
    .await
}

/// Puts a pack's messages back into the live archive; known messages keep the archive's copy.
#[tauri::command]
pub async fn knowledge_pack_merge_back(id: String) -> CommandResult<KnowledgePackOutcome> {
    blocking(move || -> CommandResult<KnowledgePackOutcome> {
        let places = Places::resolve()?;
        let folder = locate(&places, &id)?;
        let active = live_archive(&places)?;
        let paths = homedeck_core::AppPaths::resolve().map_err(CommandError::from)?;
        let max_chunk_bytes = homedeck_telegram::settings::load(&paths).max_chunk_bytes();
        let lock = ArchiveLock::acquire(&active.archive.root)?;
        let report = merge_back(&lock, &folder, max_chunk_bytes, now())?;
        let manifest = read_manifest(&folder)?;
        Ok(KnowledgePackOutcome {
            changed: report.added,
            pack: view(manifest, &folder, false),
        })
    })
    .await
}

/// Writes a pack into one `.zip` or `.7z` file the person chose.
#[tauri::command]
pub async fn knowledge_pack_export(id: String, path: String) -> CommandResult<String> {
    blocking(move || -> CommandResult<String> {
        let places = Places::resolve()?;
        let folder = locate(&places, &id)?;
        let target = absolute(&path, "the file to write")?;
        let format = ArchiveFormat::from_path(&target)
            .filter(|format| matches!(format, ArchiveFormat::Zip | ArchiveFormat::SevenZip))
            .ok_or_else(|| {
                CommandError::coded(code::PACK_REFUSED, "a pack is written as .zip or .7z")
            })?;
        export_pack(&folder, &target, format, &CancellationToken::new())?;
        Ok(homedeck_core::display_path(&target))
    })
    .await
}

/// Brings a pack file in beside the archive, after every check of an untrusted archive.
#[tauri::command]
pub async fn knowledge_pack_import(path: String) -> CommandResult<KnowledgePack> {
    blocking(move || -> CommandResult<KnowledgePack> {
        let places = Places::resolve()?;
        let active = live_archive(&places)?;
        let source = absolute(&path, "the pack file")?;
        let packs_root = packs_dir(&active.archive.root);
        let manifest = import_pack(
            &source,
            &packs_root,
            DEFAULT_LIMITS,
            &CancellationToken::new(),
        )?;
        let folder = pack_dir(&packs_root, &manifest.id)?;
        Ok(view(manifest, &folder, false))
    })
    .await
}

/// Recomputes every checksum of a pack.
#[tauri::command]
pub async fn knowledge_pack_verify(id: String) -> CommandResult<KnowledgePackCheck> {
    blocking(move || -> CommandResult<KnowledgePackCheck> {
        let report = verify_pack(&locate(&Places::resolve()?, &id)?)?;
        Ok(KnowledgePackCheck {
            matched: report.matched.len() as u64,
            changed: report.changed,
            missing: report.missing,
            unlisted: report.unlisted,
        })
    })
    .await
}

/// Lets the search and the assistant see a pack, or stops them seeing it. Files stay.
#[tauri::command]
pub async fn knowledge_pack_mount(id: String, mounted: bool) -> CommandResult<Vec<KnowledgePack>> {
    blocking(move || -> CommandResult<Vec<KnowledgePack>> {
        let places = Places::resolve()?;
        let mut registry = PackRegistry::open(&places.settings_dir)?;
        if mounted {
            registry.mount(&locate(&places, &id)?)?;
        } else {
            registry.unmount(&id, &places.data_dir)?;
        }
        registry.save()?;
        packs(&places)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_path_is_refused_before_anything_is_read() {
        let error = absolute("pack.zip", "the pack file").expect_err("relative");
        assert_eq!(error.code, Some(code::NOT_ABSOLUTE));
    }

    #[test]
    fn empty_months_mean_no_bound() {
        let chosen = pack_selection(&KnowledgePackSelection {
            title: "t".to_string(),
            chats: vec![-1],
            since_month: Some("  ".to_string()),
            until_month: Some(" 2026-11 ".to_string()),
        });
        assert_eq!(chosen.since_month, None);
        assert_eq!(chosen.until_month.as_deref(), Some("2026-11"));
    }

    #[test]
    fn an_unsafe_pack_and_a_missing_one_have_their_own_codes() {
        let refused = CommandError::from(PacksError::Unsafe("a link".to_string()));
        assert_eq!(refused.code, Some(code::PACK_REFUSED));
        let missing = CommandError::from(PacksError::NoSuchPack("x".to_string()));
        assert_eq!(missing.code, Some(code::NO_SUCH_PACK));
    }
}
